use notum_latex::{Bibliography, Options, Project, Result, Settings, Template, export_with};
use notum_parser::parse_spanned;
use std::path::Path;

fn project(src: &str, settings: Settings) -> Result<Project> {
    let paper = parse_spanned(src)?.paper;
    export_with(&paper, Path::new("."), &settings)
}

const MULTILINGUAL: &str = include_str!("fixtures/multilingual.notum");
const SOURCES: &str = r#"@sources {
@dataset{a, author={André, Éloïse}, title={Release {A}}, date={2025-01-12}, doi={10.1234/test}, file={private.pdf}}
@online{b, author={Smith, Anna}, title={Sampling guide}, date={2026}, urldate={2026-02-01}, url={https://example.org/guide}}
@article{c, author={Lee, J.}, title={Analysis}, journal={Example}, year={2023}, pages={14--17}}
@book{other, author={Secret, Person}, title={Secret data}, year=2021}
}
The data [@a; @b] and methods [@c, p. 14].

@bibliography"#;

fn bibliography(src: &str, bibliography: Bibliography) -> Result<Project> {
    project(
        src,
        Settings {
            bibliography,
            ..Default::default()
        },
    )
}

#[test]
fn biber_preserves_structured_data_and_live_citations() -> Result<()> {
    let p = bibliography(SOURCES, Bibliography::Biblatex("authoryear".into()))?;
    assert!(p.biber);
    let tex = &p.source;
    for fragment in [
        r"\usepackage[backend=biber,style=authoryear]{biblatex}",
        r"\addbibresource{references.bib}",
        r"\parencite{a,b}",
        r"\parencite[14]{c}",
        r"\printbibliography",
    ] {
        assert!(tex.contains(fragment), "{tex}");
    }
    assert!(!tex.contains("natbib") && !tex.contains("bibliographystyle"));
    let bib = std::str::from_utf8(&p.files["references.bib"])?;
    for fragment in [
        "@dataset{a,",
        "@online{b,",
        "date = {2025-01-12}",
        "urldate = {2026-02-01}",
        "journaltitle = {Example}",
        "Éloïse",
    ] {
        assert!(bib.contains(fragment), "{bib}");
    }
    for fragment in ["private.pdf", "Secret", "relax", "https://doi.org/"] {
        assert!(!bib.contains(fragment), "{bib}");
    }
    Ok(())
}

#[test]
fn bibtex_supports_named_styles_and_rejects_incompatible_choices() -> Result<()> {
    let p = bibliography(SOURCES, Bibliography::Bibtex("plainnat".into()))?;
    assert!(!p.biber);
    assert!(p.source.contains(r"\bibliographystyle{plainnat}"));
    assert!(p.source.contains(r"\usepackage[authoryear,round]{natbib}"));
    assert!(p.source.contains(r"\citep[p.~14]{c}"));
    let p = bibliography(SOURCES, Bibliography::Bibtex("unsrt".into()))?;
    assert!(p.source.contains(r"\bibliographystyle{unsrt}"));
    assert!(
        p.source
            .contains(r"\usepackage[numbers,square,sort&compress]{natbib}")
    );
    assert!(
        project(
            SOURCES,
            Settings {
                options: Options {
                    template: Template::Acm,
                    ..Default::default()
                },
                bibliography: Bibliography::Biblatex("apa".into()),
                ..Default::default()
            }
        )
        .is_err()
    );
    for name in [
        "",
        "../style",
        "alpha.bst",
        "plain\\input{x}",
        "apa,backend=bibtex",
        "@evil",
        "my style",
    ] {
        for style in [
            Bibliography::Biblatex(name.into()),
            Bibliography::Bibtex(name.into()),
        ] {
            assert!(bibliography("No references.", style).is_err());
        }
    }
    Ok(())
}

#[test]
fn script_runs_keep_text_and_math_distinct_in_prose_and_bibliography() -> Result<()> {
    let p = project(
        MULTILINGUAL,
        Settings {
            language: Some("en".into()),
            bibliography: Bibliography::Biblatex("authoryear".into()),
            ..Default::default()
        },
    )?;
    assert!(p.requires_unicode);
    for s in [
        r"\NotumGreek{Αθήνα}",
        r"\NotumHebrew{ירושלים}.",
        r"\NotumHebrew{שלום עולם.}",
        r"\NotumRTL{\NotumHebrew{תוצאות}\NotumLTR{ Open Science }\NotumHebrew{היום.}}",
        r"\NotumCyrillic{Москва}",
        r"\ensuremath{\beta}",
        r"\usepackage[shorthands=off,ngerman,english]{babel}",
        r"\foreignlanguage{ngerman}",
        r"\raggedleft",
        r"\beginR #1\endR",
        r"\textdir TRT",
        "LinLibertine_R.otf",
    ] {
        assert!(p.source.contains(s), "{s}: {}", p.source);
    }
    let bib = std::str::from_utf8(&p.files["references.bib"])?;
    for s in [
        r"\NotumCyrillic{Смирнова}",
        r"\NotumGreek{Ανάλυση δεδομένων}",
        r"\NotumArabic{دليل البحث}",
        r"\NotumHebrew{מחקר}",
    ] {
        assert!(bib.contains(s), "{s}: {bib}");
    }
    assert!(p.files.contains_key("OFL-Arabic.txt"));
    assert!(!p.files.contains_key("OFL-Han.txt"));
    Ok(())
}

#[test]
fn language_options_are_closed_and_local_to_the_document() -> Result<()> {
    let plain = project("Measure β.", Settings::default())?;
    assert!(!plain.source.contains("{babel}"));
    assert!(!plain.requires_unicode);
    let text = "A short example.";
    for (tag, name) in [
        ("en-GB", "british"),
        ("pt-BR", "brazilian"),
        ("fr", "french"),
        ("ru", "russian"),
        ("el", "greek"),
        ("uk", "ukrainian"),
    ] {
        let p = project(
            text,
            Settings {
                language: Some(tag.into()),
                ..Default::default()
            },
        )?;
        assert!(
            p.source.contains(&format!(",{name}]{{babel}}")),
            "{}",
            p.source
        );
        if matches!(tag, "ru" | "el" | "uk") {
            assert!(p.requires_unicode);
            assert!(p.source.contains(&format!(r"\babelfont[{name}]{{rm}}")));
        }
    }
    assert!(
        project(
            text,
            Settings {
                language: Some(r"de]\input{x}".into()),
                ..Default::default()
            }
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn advanced_displays_use_native_inner_environments_and_one_label_each() -> Result<()> {
    let p = project(
        r#"@equation(id: flux) { \ooint_S u + \oiiint_V v }
@equation(id: derivation) { \begin{split}x &= y \\ &= z\end{split} }
@equation(id: limits) { \begin{alignat}{2} x&=1&  y&=2 \\ z&=3&   w&=4\end{alignat} }
@equation(id: gathered) { \begin{gather}a=b \\ c=d\end{gather} }
@equation(id: multi) { \begin{multline}a+b \\ +c\end{multline} }
A small matrix $\begin{smallmatrix}a&b\\c&d\end{smallmatrix}$ over $ℝ$."#,
        Settings::default(),
    )?;
    for s in [
        r"\providecommand{\ooint}",
        r"\ooint_{S}",
        r"\oiiint_{V}",
        r"\begin{split}",
        r"\begin{alignedat}{2}",
        r"\begin{gathered}",
        r"\begin{multlined}",
        r"\begin{smallmatrix}",
        r"\mathbb{R}",
    ] {
        assert!(p.source.contains(s), "{s}: {}", p.source);
    }
    for key in ["flux", "derivation", "limits", "gathered", "multi"] {
        assert_eq!(p.source.matches(&format!(r"\label{{{key}}}")).count(), 1);
    }
    Ok(())
}

#[test]
fn anonymous_projects_omit_uncited_byline_sources() -> Result<()> {
    let source = r#"@sources {
@book{byline, author={Author, Anna}, title={Private details}, year=2026}
@book{data, author={Doe, A.}, title={Public data}, year=2021}
}
@title { Experiment }
@author { Anna Author [@byline] }
Source [@data].
@bibliography"#;
    for backend in [Bibliography::Auto, Bibliography::Biblatex("numeric".into())] {
        let settings = Settings {
            anonymous: true,
            bibliography: backend,
            ..Default::default()
        };
        let p = project(source, settings.clone())?;
        let bib = std::str::from_utf8(&p.files["references.bib"])?;
        assert!(
            !bib.contains("Private details") && bib.contains("Public data"),
            "{bib}"
        );
        assert!(!p.cited_keys.contains_key("byline"));
        let none = project(&source.replace("Source [@data].", "Details."), settings)?;
        assert!(none.cited_keys.is_empty());
        assert!(!none.files.contains_key("references.bib"));
        assert!(!none.source.contains("bibliography"));
        assert!(!none.biber);
    }
    Ok(())
}
