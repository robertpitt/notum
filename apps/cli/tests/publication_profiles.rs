//! Standard PDF stays unchanged. Specialist files are independently selectable
//! and must use the same content through typed and cached-page adapters.
use lopdf::Document;
use notum_pdf::{Profile, export_placed_with, export_svg_with};
use notum_svg::{Output, Prepared, Project, SourceKind, font_dir};
use std::{fs, path::Path, process::Command};

fn paper(group: &str, stem: &str, profiles: &[Profile<'_>]) {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/roadmap")
        .join(group);
    let source = fs::read_to_string(base.join(format!("{stem}.notum"))).unwrap();
    let (_, parsed) = Project::parse_as(&source, &base, SourceKind::Notum).unwrap();
    let prepared = Prepared::new(parsed.paper, &base).unwrap();
    let (svg, report) = prepared.typeset(&font_dir(), Output::SvgAndPrint).unwrap();
    let pages = svg.iter().map(|s| s.as_str()).collect::<Vec<_>>();
    let ordinary = notum_pdf::export_placed(&report.pages, &font_dir()).unwrap();
    for &profile in profiles {
        let pdf = export_placed_with(&report.pages, &font_dir(), profile).unwrap();
        assert!(pdf != ordinary);
        assert!(
            pdf == export_svg_with(&pages, &font_dir(), profile).unwrap(),
            "{group}"
        );
        let doc = Document::load_mem(&pdf).unwrap();
        assert_eq!(doc.trailer.get(b"ID").unwrap().as_array().unwrap().len(), 2);
        let catalog = doc.catalog().unwrap();
        let metadata = catalog.get(b"Metadata").unwrap().as_reference().unwrap();
        let stream = doc.get_object(metadata).unwrap().as_stream().unwrap();
        assert!(!stream.dict.has(b"Filter"));
        let xml = std::str::from_utf8(&stream.content).unwrap();
        let parsed = roxmltree::Document::parse(xml).unwrap();
        assert!(parsed.descendants().any(|n| {
            n.has_tag_name(("http://www.w3.org/1999/02/22-rdf-syntax-ns#", "li"))
                && n.text() == Some(TITLE)
        }));
        match profile {
            Profile::Ua1 { .. } => {
                assert!(xml.contains("pdfuaid:part"));
                assert!(!xml.contains("pdfaid:part"));
                assert!(
                    catalog
                        .get(b"ViewerPreferences")
                        .unwrap()
                        .as_dict()
                        .unwrap()
                        .get(b"DisplayDocTitle")
                        .unwrap()
                        .as_bool()
                        .unwrap()
                );
                for page in doc.get_pages().values() {
                    for link in doc.get_page_annotations(*page).unwrap() {
                        assert!(!link.get(b"Contents").unwrap().as_str().unwrap().is_empty());
                    }
                }
            }
            Profile::A2u { .. } => {
                assert!(xml.contains("pdfaid:conformance"));
                assert!(!xml.contains("pdfuaid:part"));
                assert!(catalog.has(b"OutputIntents"));
            }
            Profile::Press { .. } => {
                assert_eq!(doc.version, "1.6");
                assert!(xml.contains("PDF/X-4"));
                assert!(!xml.contains("pdfaid:part") && !xml.contains("pdfuaid:part"));
                let mm = "http://ns.adobe.com/xap/1.0/mm/";
                for name in ["VersionID", "DocumentID", "RenditionClass"] {
                    assert!(
                        parsed
                            .descendants()
                            .any(|n| n.has_tag_name((mm, name)) && n.text().is_some())
                    );
                }
                assert!(parsed.descendants().any(|n| {
                    n.has_tag_name(("http://ns.adobe.com/pdf/1.3/", "Trapped"))
                        && n.text() == Some("False")
                }));
                assert!(catalog.has(b"OutputIntents"));
                for page in doc.get_pages().values() {
                    let dict = doc.get_dictionary(*page).unwrap();
                    let group = dict.get(b"Group").unwrap().as_dict().unwrap();
                    assert_eq!(group.get(b"S").unwrap().as_name().unwrap(), b"Transparency");
                    assert!(group.get(b"CS").unwrap().as_array().is_ok());
                    assert!(dict.has(b"BleedBox") && dict.has(b"TrimBox"));
                    assert!(doc.get_page_annotations(*page).unwrap().is_empty());
                }
            }
            Profile::Standard => unreachable!(),
        }
    }
}

const TITLE: &str = "R&D <2026> / Δ";

#[test]
fn accessible_profiles_agree_on_all_four_workflows() {
    for (group, stem) in [
        ("paper", "main"),
        ("book", "main"),
        ("teaching", "handout"),
        ("design", "main"),
    ] {
        paper(group, stem, &[Profile::Ua1 { title: TITLE }]);
    }
}

#[test]
#[ignore = "requires user-approved RGB and CMYK profiles"]
fn check_colour_managed_profiles_with_local_icc_files() {
    let rgb = fs::read(std::env::var_os("NOTUM_TEST_RGB").unwrap()).unwrap();
    let cmyk = fs::read(std::env::var_os("NOTUM_TEST_CMYK").unwrap()).unwrap();
    let press = |bleed_mm| Profile::Press {
        title: TITLE,
        rgb: &rgb,
        cmyk: &cmyk,
        condition: "Test print",
        bleed_mm,
    };
    for (group, stem) in [
        ("paper", "main"),
        ("book", "main"),
        ("teaching", "handout"),
        ("design", "main"),
    ] {
        paper(
            group,
            stem,
            &[
                Profile::A2u {
                    title: TITLE,
                    rgb: &rgb,
                },
                press(3.),
            ],
        );
    }
    let pages = [r#"<svg width="200" height="300"/>"#];
    for profile in [
        Profile::A2u {
            title: TITLE,
            rgb: &cmyk,
        },
        press(f64::NAN),
        press(45.),
        press(-1.),
    ] {
        assert!(export_svg_with(&pages, &font_dir(), profile).is_err());
    }
}

#[test]
fn missing_data_and_malformed_profiles_do_not_replace_a_good_build() {
    let dir = std::env::temp_dir().join(format!("notum-profile-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.join("root.notum");
    fs::write(&root, "# First section\n\nText.").unwrap();
    fs::write(dir.join("bad.icc"), b"not an ICC").unwrap();
    let build = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_notum"))
            .current_dir(&dir)
            .args(["build", "root.notum", "--out", "proof", "--replace"])
            .args(args)
            .output()
            .unwrap()
    };
    assert!(
        build(&["--format", "pdf,pdf-ua1", "--pdf-title", TITLE])
            .status
            .success()
    );
    let good = fs::read(dir.join("proof/root.ua1.pdf")).unwrap();
    let doc = Document::load_mem(&good).unwrap();
    assert!(
        doc.objects
            .values()
            .filter_map(|o| o.as_dict().ok())
            .any(|d| d.get(b"S").and_then(|o| o.as_name()).ok() == Some(b"H1"))
    );
    for args in [
        &["--format", "pdf-ua1"][..],
        &["--format", "pdf-a2u", "--pdf-title", TITLE],
        &[
            "--format",
            "pdf-a2u",
            "--pdf-title",
            TITLE,
            "--rgb-icc",
            "bad.icc",
        ],
        &[
            "--format",
            "press-proof",
            "--pdf-title",
            TITLE,
            "--rgb-icc",
            "bad.icc",
        ],
        &["--format", "html", "--pdf-title", TITLE],
        &["--format", "pdf-ua1", "--pdf-title", "   "],
    ] {
        assert!(!build(args).status.success());
        assert!(fs::read(dir.join("proof/root.ua1.pdf")).unwrap() == good);
    }
    fs::write(&root, "@draw { @circle((20,20),5) }").unwrap();
    let failed = build(&["--format", "pdf,pdf-ua1", "--pdf-title", TITLE]);
    assert!(String::from_utf8_lossy(&failed.stderr).contains("description"));
    assert!(fs::read(dir.join("proof/root.ua1.pdf")).unwrap() == good);
    fs::remove_dir_all(dir).unwrap();
}
