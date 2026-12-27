use notum_latex::{Options, Project, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn project(source: &str, body_only: bool) -> Project {
    let paper = parse_spanned(source).unwrap().paper;
    export(
        &paper,
        Path::new("."),
        Options {
            body_only,
            ..Options::default()
        },
    )
    .unwrap()
}

#[test]
fn embeds_only_the_relevant_verified_face_and_notice() {
    let latin = project("Café, tea and rice.", false);
    assert!(!latin.source.contains("NotumHan"));
    assert!(latin.files.is_empty());
    let han = project("Rice 米 and 甜点，汤。", false);
    assert!(
        han.source
            .contains(r"Rice \NotumHan{米} and \NotumHan{甜点，汤。}")
    );
    assert!(han.source.starts_with("\\documentclass{article}\n"));
    assert_eq!(han.files.len(), 2);
    assert_eq!(
        &han.files["NotumHan-Regular.ttf"],
        &notum_fonts::bundled_fallbacks().unwrap()[1]
    );
    assert!(han.files["OFL-Han.txt"].starts_with(b"Copyright"));
    assert!(!han.warnings.iter().any(|w| w.contains("font coverage")));
    assert!(han.zip().is_ok());
}

#[test]
fn keeps_logical_arabic_in_one_directional_run_with_numbers() {
    let text = "وقت الانتظار هو 12 دقيقة للمائدة رقم 15";
    let p = project(&format!("@paragraph(lang: ar) {{ {text} }}"), false);
    assert!(p.source.contains(&format!(r"\NotumArabic{{{text}}}")));
    assert!(p.source.contains(r"\beginR #1\endR"));
    assert_eq!(p.files.len(), 2);
    assert!(p.files.contains_key("NotumArabic-Regular.ttf"));
    assert!(p.files["OFL-Arabic.txt"].starts_with(b"Copyright"));
    assert!(p.warnings.iter().any(|w| w.contains("XeLaTeX")));
    assert!(!p.warnings.iter().any(|w| w.contains("font coverage")));
}

#[test]
fn mixed_scripts_escape_tex_and_keep_setup_out_of_body() {
    let p = project("米 & شاي 12% + ماء", true);
    assert!(
        p.source
            .contains(r"\NotumHan{米} \& \NotumArabic{شاي 12}\% + \NotumArabic{ماء}")
    );
    assert_eq!(p.files.len(), 4);
    assert!(p.source.contains("% \\usepackage[no-math]{fontspec}"));
    assert!(!p.source.contains("\n\\newfontfamily"));
}

#[test]
fn flags_characters_outside_the_bundled_han_subset() {
    let p = project("Rare 龘", false);
    assert!(p.source.contains(r"\NotumHan{龘}"));
    assert!(p.warnings.iter().any(|w| w.contains("font coverage")));
}

#[test]
fn scientific_prose_keeps_symbols_and_bookmarks_without_a_font_bundle() {
    for template in [
        notum_latex::Template::Article,
        notum_latex::Template::Ieee,
        notum_latex::Template::Acm,
    ] {
        let paper = parse_spanned("@title { β and μ }\n# Growth ± 3\n\n−10 °C ≤ 5 μm², CO₂ and Ω.")
            .unwrap()
            .paper;
        let p = export(
            &paper,
            Path::new("."),
            Options {
                template,
                body_only: false,
            },
        )
        .unwrap();
        for expected in [
            r"\ensuremath{\beta}",
            r"\ensuremath{\mu}",
            r"\ensuremath{-}",
            r"\ensuremath{\pm}",
            r"\ensuremath{\Omega}",
            r"\unichar{946}",
        ] {
            assert!(p.source.contains(expected), "{expected}: {}", p.source);
        }
        assert!(p.files.is_empty());
        assert!(!p.warnings.iter().any(|w| w.contains("font coverage")));
    }
}

#[test]
fn identifies_unavailable_characters_and_their_source_lines() {
    let p = project("Latin.\n\nSnowman ☃ ☃ and 龘", false);
    let warnings = p
        .warnings
        .iter()
        .filter(|w| w.contains("font coverage"))
        .collect::<Vec<_>>();
    assert_eq!(warnings.len(), 2);
    assert!(
        warnings.iter().all(|w| w.starts_with("line 3: ")),
        "{warnings:?}"
    );
    assert!(warnings.iter().any(|w| w.contains("U+2603")));
    assert!(warnings.iter().any(|w| w.contains("U+9F98")));
    assert!(p.source.contains(r"\ifdefined\luatexversion"));
    assert!(p.source.contains(r"\PackageError{notum}"));
}
