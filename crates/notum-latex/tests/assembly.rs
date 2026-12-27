use notum_latex::{Bibliography, Settings, Template, export_with, valid_filename};
use std::path::Path;

const PAPER: &str = r#"@title { Study of water }
@author(affiliation: "Example Lab", email: "lee@example.org") { Lee Jones }
@abstract { We describe two runs. }
@chapter(id: methods) { Experimental methods }
Measure twice. See @ref(second).
@graph(id: steps, caption: "Procedure") {
 A -> B
}
@chapter(id: second) { Measurements }
Values agree.
@code {
\end{document}
}
More results."#;

#[test]
fn split_chapters_retain_links_verbatim_and_origins() {
    let p = notum_parser::parse_spanned(PAPER).unwrap().paper;
    let settings = Settings {
        options: notum_latex::Options {
            template: Template::Thesis,
            body_only: false,
        },
        split: true,
        ..Default::default()
    };
    let project = export_with(&p, Path::new("."), &settings).unwrap();
    assert!(project.source.contains(r"\input{preamble.tex}"));
    assert_eq!(project.source.matches(r"\input{chapters/").count(), 2);
    assert!(project.files.contains_key("figures/figure-01-steps.pdf"));
    let file = |suffix: &str| {
        project
            .files
            .iter()
            .find(|(name, _)| name.ends_with(suffix))
            .unwrap()
    };
    let (name, contents) = file("experimental-methods.tex");
    let data = std::str::from_utf8(contents).unwrap();
    assert!(data.contains(r"\ref{second}"));
    let line = data
        .lines()
        .position(|s| s.contains("Measure twice"))
        .unwrap()
        + 1;
    assert_eq!(project.file_line(name, line), Some(5));
    let second = std::str::from_utf8(file("measurements.tex").1).unwrap();
    assert!(second.contains("\\end{document}\n\\end{verbatim}"));
    assert!(second.contains("More results."));
    assert_eq!(project.zip().unwrap(), project.zip().unwrap());
}

#[test]
fn anonymous_split_files_do_not_leak_authors_or_heading_filenames() {
    let p = notum_parser::parse_spanned(PAPER).unwrap().paper;
    let project = export_with(
        &p,
        Path::new("."),
        &Settings {
            split: true,
            anonymous: true,
            ..Default::default()
        },
    )
    .unwrap();
    let zip = project.zip().unwrap();
    for secret in [
        "Lee Jones",
        "lee@example.org",
        "Example Lab",
        "experimental-methods.tex",
    ] {
        assert!(!zip.windows(secret.len()).any(|p| p == secret.as_bytes()));
    }
    assert!(project.files.contains_key("chapters/01-chapter.tex"));
}

#[test]
fn anonymous_figures_drop_author_metadata_and_preserve_pixels() {
    // A 1x1 PNG with a tEXt chunk recording the author's name.
    let tagged = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGM4kWIEAANWAV/oF4RSAAAAEHRFWHRBdXRob3IATGVlIEpvbmVzG4vJlwAAAABJRU5ErkJggg==";
    let paper = notum_parser::parse_spanned(&format!(r#"@figure("{tagged}") {{ Detail }}"#))
        .unwrap()
        .paper;
    let render = |anonymous| {
        let mut project = export_with(
            &paper,
            Path::new("."),
            &Settings {
                anonymous,
                ..Default::default()
            },
        )
        .unwrap();
        project.files.remove("figure-0.png").unwrap()
    };
    let original = render(false);
    let record = b"tEXtAuthor\0Lee Jones";
    let pos = original
        .windows(record.len())
        .position(|s| s == record)
        .unwrap();
    // Remove the complete chunk, including the length and CRC.
    let expected = [&original[..pos - 4], &original[pos + record.len() + 4..]].concat();
    assert_eq!(render(true), expected);
}

#[test]
fn split_bibliography_data_and_commands_agree() {
    let p = notum_parser::parse_spanned(include_str!(
        "../../../apps/cli/tests/fixtures/latex-journal.notum"
    ))
    .unwrap()
    .paper;
    for bibliography in [
        Bibliography::Auto,
        Bibliography::Biblatex("authoryear".into()),
    ] {
        let project = export_with(
            &p,
            Path::new("."),
            &Settings {
                split: true,
                bibliography,
                ..Default::default()
            },
        )
        .unwrap();
        assert!(project.files.contains_key("bibliography/references.bib"));
        let source = String::from_utf8_lossy(&project.zip().unwrap()).into_owned();
        if project.biber {
            assert!(source.contains(r"\addbibresource{bibliography/references.bib}"));
        } else {
            assert!(source.contains(r"\bibliography{bibliography/references}"));
        }
    }
}

#[test]
fn nested_paths_cannot_escape_the_project_or_alias_windows_devices() {
    for path in [
        "/foo.tex",
        "a//b",
        "C:/foo",
        "../a",
        "a/./b",
        "a/../b",
        "u\\dir",
        "x/CON.tex",
        "nul",
        "aux.tex",
        "com1.test",
        ".git/config",
        "a.",
        "test\n.sty",
    ] {
        assert!(!valid_filename(path), "{path}");
    }
    assert!(valid_filename("chapters/02-example.tex"));
    let mut p = notum_latex::Project::default();
    p.files.insert("a/Foo.sty".into(), vec![]);
    p.files.insert("a/foo.sty".into(), vec![]);
    assert!(p.zip().is_err());
    p.files.remove("a/Foo.sty");
    p.files.insert("A".into(), vec![]);
    assert!(p.zip().is_err());
}
