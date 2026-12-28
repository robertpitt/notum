use std::{fs, path::Path, process::Command};

#[test]
fn transfer_only_the_dependency_closure_and_keep_conflicting_copies() {
    let temp = std::env::temp_dir().join(format!("notum-exchange-{}", std::process::id()));
    fs::create_dir(&temp).unwrap();
    let run = |args: &[&str], expected: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&temp)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            expected,
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    let paper = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/roadmap/paper");
    for entry in fs::read_dir(paper).unwrap() {
        let file = entry.unwrap();
        if file.path().is_file() {
            fs::copy(file.path(), temp.join(file.file_name())).unwrap();
        }
    }
    fs::write(temp.join("answers.notum"), "private").unwrap();
    run(&["pack", "main.notum", "--out", "dispatch"], true);
    let package = "dispatch/main.notum-project";
    let bytes = fs::read(temp.join(package)).unwrap();
    let manifest = notum_assets::Package::decode(&bytes).unwrap();
    for name in [
        "main.notum",
        "method.notum",
        "clock.svg",
        "research.bib",
        "observations.csv",
    ] {
        assert!(manifest.files.contains_key(name), "{name}");
    }
    assert!(!manifest.files.contains_key("answers.notum"));
    for extra in [true, false] {
        let mut bad = manifest.clone();
        if extra {
            bad.files
                .insert("answers.notum".into(), b"private".to_vec());
        } else {
            bad.files.remove("research.bib");
        }
        fs::write(temp.join("bad.notum-project"), bad.encode().unwrap()).unwrap();
        run(&["unpack", "bad.notum-project", "--out", "invalid"], false);
        assert!(!temp.join("invalid").exists());
    }
    run(&["unpack", package, "--out", "received"], true);
    for (input, dir) in [("main.notum", "before"), ("received/main.notum", "after")] {
        run(
            &["build", input, "--format", "pdf,html,svg", "--out", dir],
            true,
        );
    }
    for entry in fs::read_dir(temp.join("before")).unwrap() {
        let file = entry.unwrap();
        assert_eq!(
            fs::read(file.path()).unwrap(),
            fs::read(temp.join("after").join(file.file_name())).unwrap()
        );
    }
    let incompatible = Command::new(env!("CARGO_BIN_EXE_notum"))
        .current_dir(&temp)
        .env("NOTUM_FALLBACK_FONTS", "private.otf")
        .args(["unpack", package, "--out", "wrong-fonts"])
        .output()
        .unwrap();
    assert!(!incompatible.status.success());
    assert!(String::from_utf8_lossy(&incompatible.stderr).contains("requires bundled faces"));
    assert!(!temp.join("wrong-fonts").exists());
    let path = temp.join("received/method.notum");
    fs::write(&path, b"local revision").unwrap();
    run(&["unpack", package, "--out", "received"], false);
    assert_eq!(fs::read(path).unwrap(), b"local revision");
    assert_eq!(fs::read(temp.join(package)).unwrap(), bytes);
    fs::remove_dir_all(temp).unwrap();
}

#[test]
fn portable_faces_settings_and_preview_follow_one_revision() -> notum_svg::Result<()> {
    use notum_pdf::Profile::Standard;
    use notum_svg::{Document, Project, font_dir};
    use sha2::{Digest, Sha256};
    let temp =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("portable-{}", std::process::id()));
    let fonts = temp.join("fonts/project-press");
    fs::create_dir_all(&fonts)?;
    let input = temp.join("press.notum");
    let settings = temp.join("press.notum.settings.json");
    let source = "@page(font: project-press, math_font: pagella)\n@title { Portable }\nBold **word** and $x^2$.";
    fs::write(&input, source)?;
    fs::write(
        &settings,
        r#"{"version":1,"share":true,"formats":["pdf","html","latex-zip","pdf-ua1"],"template":"article","title":"Portable"}"#,
    )?;
    let face_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/notum-fonts/assets");
    let prepare = |swap: bool| -> notum_svg::Result<()> {
        let mut hashes = std::collections::BTreeMap::new();
        for (name, origin) in [
            (
                "regular.otf",
                if swap {
                    "texgyrepagella-bold.otf"
                } else {
                    "texgyrepagella-regular.otf"
                },
            ),
            ("bold.otf", "texgyrepagella-bold.otf"),
            ("italic.otf", "texgyrepagella-italic.otf"),
            ("LICENSE.txt", "tg-GUST-FONT-LICENSE.txt"),
        ] {
            let bytes = fs::read(face_dir.join(origin))?;
            hashes.insert(name, format!("{:x}", Sha256::digest(&bytes)));
            fs::write(fonts.join(name), bytes)?;
        }
        fs::write(
            fonts.join("permit.json"),
            serde_json::to_vec(&serde_json::json!({"embed":true,"transfer":true,"sha256":hashes}))?,
        )?;
        Ok(())
    };
    let cli = |args: &[&str], ok: bool| {
        let out = Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&temp)
            .args(args)
            .output()
            .unwrap();
        assert_eq!(
            out.status.success(),
            ok,
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    prepare(false)?;
    fs::write(fonts.join("unused.otf"), "must stay local")?;
    let archive = notum_svg::pack_project(&input, source)?;
    let inspected = cli(&["pack", "press.notum", "--inspect"], true);
    assert_eq!(
        &inspected[..inspected.len() - 1],
        &archive[4..4 + inspected.len() - 1]
    );
    let copy = notum_svg::unpack_project(&archive, &temp.join("copy"))?;
    assert_eq!(notum_svg::pack_project(&copy, source)?, archive);
    assert!(!temp.join("copy/fonts/project-press/unused.otf").exists());
    cli(
        &[
            "build",
            "press.notum",
            "--project-settings",
            "--out",
            "first",
        ],
        true,
    );
    cli(
        &[
            "build",
            "copy/press.notum",
            "--project-settings",
            "--out",
            "second",
        ],
        true,
    );
    for ext in ["pdf", "ua1.pdf", "html", "zip"] {
        let file = format!("press.{ext}");
        assert!(
            fs::read(temp.join("first").join(&file))? == fs::read(temp.join("second").join(file))?
        );
    }
    cli(
        &[
            "build",
            "press.notum",
            "--project-settings",
            "--format",
            "pdf",
            "--out",
            "bad",
        ],
        false,
    );
    cli(
        &[
            "build",
            "press.notum",
            "--project-settings",
            "--template",
            "book",
            "--out",
            "bad",
        ],
        false,
    );
    assert!(!temp.join("bad").exists());
    cli(
        &[
            "build",
            "press.notum",
            "--project-settings",
            "--bundle",
            "--out",
            "delivery",
        ],
        true,
    );
    let approved = notum_assets::BuildRequest::read(&temp, "press.notum")?.unwrap();
    let bundle = fs::read(temp.join("delivery/press.delivery.zip"))?;
    assert!(bundle == notum_publish::replay_confirmed(&input, source, None, None, &approved)?);
    assert!(bundle.starts_with(b"PK\x03\x04"));
    let mut changed = notum_assets::BuildRequest::decode(&approved.encode()?)?;
    changed.formats = vec!["pdf".into()];
    changed.title = None;
    changed.template = None;
    assert!(notum_publish::replay_confirmed(&input, source, None, None, &changed).is_err());
    let mut session = notum_session::Session::with_source_map();
    session.update(source, &temp)?;
    let pages = session.document().unwrap().pages.clone();
    let svg = [pages[0].as_str()];
    let (_, parsed) = Project::parse(source, &temp)?;
    let report = Document::for_print(parsed, &temp)?;
    let from_svg = || notum_pdf::export_svg_in(&svg, &font_dir(), Standard, &temp);
    let from_placed = || notum_pdf::export_placed_in(&report.pages, &font_dir(), Standard, &temp);
    assert!(from_svg()? == from_placed()?);
    assert!(notum_pdf::export_svg(&svg, &font_dir()).is_err());
    fs::write(fonts.join("LICENSE.txt"), "different")?;
    assert!(session.update(source, &temp).is_err());
    assert_eq!(session.document().unwrap().pages, pages);
    assert!(notum_svg::pack_project(&input, source).is_err());
    prepare(true)?;
    assert!(from_svg().is_err() && from_placed().is_err());
    session.update(source, &temp)?;
    assert_ne!(session.document().unwrap().pages, pages);
    assert!(session.document().unwrap().pages == Document::from_source(source, &temp)?.pages);
    prepare(false)?;
    session.update(source, &temp)?;
    assert!(session.document().unwrap().pages == pages);
    fs::write(
        &settings,
        r#"{"version":1,"share":true,"formats":["pdf"],"out":"private"}"#,
    )?;
    assert!(notum_svg::pack_project(&input, source).is_err());
    fs::remove_dir_all(temp)?;
    Ok(())
}

#[test]
fn compare_source_and_companion_changes_before_writing_a_new_copy() -> notum_svg::Result<()> {
    use notum_publish::{Change, Review};
    let base = Path::new("tests/fixtures/roadmap/paper/main.notum");
    let original = notum_svg::pack_project(base, &fs::read_to_string(base)?)?;
    let mut local = notum_assets::Package::decode(&original)?;
    let mut incoming = local.clone();
    for (branch, suffix) in [(&mut local, "local"), (&mut incoming, "incoming")] {
        for name in ["main.notum", "method.notum"] {
            branch
                .files
                .get_mut(name)
                .unwrap()
                .extend_from_slice(format!("\n// {suffix}\n").as_bytes());
        }
        let data = branch.files.get_mut("observations.csv").unwrap();
        let n = data.iter().position(|c| *c == b'6').unwrap();
        data[n] = if suffix == "local" { b'5' } else { b'4' };
    }
    local.files.get_mut("research.bib").unwrap().push(b'\n');
    incoming.files.get_mut("clock.svg").unwrap().push(b'\n');
    let review = Review::new(&original, &local.encode()?, &incoming.encode()?)?;
    assert!(review.has_conflicts());
    assert_eq!(review.changes()["observations.csv"], Change::Conflict);
    assert_eq!(review.changes()["clock.svg"], Change::Incoming);
    assert_eq!(review.changes()["research.bib"], Change::Local);
    assert!(review.resolve(None).is_err());
    let bytes = review.resolve_files(|name| Some(name == "method.notum"))?;
    let merged = notum_svg::decode_project(&bytes)?;
    for name in ["main.notum", "research.bib", "observations.csv"] {
        assert_eq!(merged.files[name], local.files[name]);
    }
    for name in ["method.notum", "clock.svg"] {
        assert_eq!(merged.files[name], incoming.files[name]);
    }
    let same = Review::new(&original, &bytes, &bytes)?;
    assert!(!same.has_conflicts());
    assert!(same.changes().values().all(|v| *v == Change::SameEdit));
    assert!(same.resolve(None)? == bytes);
    Ok(())
}

#[test]
fn resolving_a_deletion_cannot_drop_a_required_companion() -> notum_svg::Result<()> {
    use notum_publish::Review;
    use std::collections::BTreeMap;
    let package = |text: &str, part: Option<&str>| {
        let mut files = BTreeMap::from([("task.notum".to_owned(), text.as_bytes().to_vec())]);
        if let Some(fragment) = part {
            files.insert("part.notum".into(), fragment.as_bytes().to_vec());
        }
        notum_assets::Package {
            root: "task.notum".into(),
            files,
        }
        .encode()
    };
    let base = package(r#"@include("part.notum")"#, Some("First"))?;
    let delete = package("Replacement", None)?;
    let edit = package(r#"@include("part.notum")"#, Some("Revised"))?;
    let review = Review::new(&base, &delete, &edit)?;
    assert!(review.summary().contains("local deletion"));
    assert!(review.resolve(None).is_err());
    assert!(review.resolve(Some(false))? == delete);
    // The incoming fragment would become unrelated to the replacement root.
    assert!(review.resolve(Some(true)).is_err());
    assert!(Review::new(&base, &delete, &edit[..edit.len() - 1]).is_err());
    Ok(())
}
