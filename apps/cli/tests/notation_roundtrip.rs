//! Keep per-document notation editable without changing the rendered mathematics.
use notum_latex::{Options, export};
use notum_math_expand::extract_recovered;
use notum_session::Session;
use notum_svg::{Document, Result, font_dir, language::parse_spanned};
use std::path::Path;

#[derive(PartialEq)]
struct Revision {
    html: String,
    tex: String,
    pdf: Vec<u8>,
}

fn render(session: &mut Session, source: &str) -> Result<Revision> {
    let dir = Path::new(".");
    session.update(source, dir)?;
    let parsed = session.parsed().unwrap();
    let html = notum_html::export(parsed, dir)?;
    let tex = export(&parsed.paper, dir, Options::default())?.source;
    let (clean, placements) = Document::for_output(parse_spanned(source)?, dir, true)?;
    let current = &session.document().unwrap().pages;
    assert!(
        current == &clean.pages,
        "stale preview after a notation edit"
    );
    let pdf = notum_pdf::export_placed(&placements.pages, &font_dir())?;
    assert!(pdf == notum_pdf::export(current, &font_dir())?);
    Ok(Revision { html, tex, pdf })
}

#[test]
fn changing_a_scoped_definition_leaves_the_outer_meaning_intact() -> Result<()> {
    let mut session = Session::default();
    let mut snapshots = Vec::new();
    for letter in ["x", "y", "x"] {
        let source = format!(
            r"@math {{ \newcommand{{\Local}}{{z}} }}
Before $\Local$.
@columns(2) {{
    @math {{ \newcommand{{\Local}}{{{letter}}} }}
    Within $\Local$.
}}
After $\Local$."
        );
        let revision = render(&mut session, &source)?;
        let Revision { html, tex, .. } = &revision;
        assert_eq!(html.matches(">z</mi>").count(), 2);
        assert_eq!(html.matches(&format!(">{letter}</mi>")).count(), 1);
        assert!(!tex.contains(r"\newcommand{\Local}"));
        assert!(tex.contains("Before $z$.") && tex.contains("After $z$."));
        assert!(tex.contains(&format!("Within ${letter}$.")));
        snapshots.push(revision);
    }
    assert!(snapshots[0].pdf != snapshots[1].pdf);
    assert!(snapshots[0] == snapshots[2]);
    Ok(())
}

#[test]
fn imported_notation_survives_edits_undo_and_handoff() -> Result<()> {
    let mut session = Session::default();
    let mut pages = Vec::new();
    for (name, style) in [
        ("F", "mathbb"),
        ("F", "mathbf"),
        ("F", "mathbb"),
        ("Field", "mathbb"),
    ] {
        let tex = format!(
            r"\newcommand{{\{name}}}{{\{style}{{F}}}}
\newcommand{{\vect}}[1]{{\mathbf{{#1}}}}
\newcommand{{\paint}}{{}}
\newcommand{{\NotUsed}}{{q}}
\begin{{document}}"
        );
        let definitions = extract_recovered(&tex, &[name, "vect", "paint"])?;
        assert_eq!(definitions.imported, 3);
        let source = format!(
            r"{}
Let $\paint{{\{name}}}$ be a field.
@equation {{ \vect{{x}} \in \{name} }}",
            definitions.source
        );
        let Revision {
            html,
            tex: exported,
            pdf,
        } = render(&mut session, &source)?;
        assert!(
            exported.contains(&format!(r"\newcommand{{\{name}}}{{\{style}{{F}}}}")),
            "lost the current definition of \\{name} in {exported}"
        );
        assert!(exported.contains(r"\newcommand{\vect}[1]{\mathbf{#1}}"));
        assert!(exported.contains(r"\newcommand{\paint}{}"));
        assert!(exported.contains(&format!(r"\paint{{\{name}}}")));
        assert!(exported.contains(&format!(r"\vect{{x}} \in \{name}")));
        assert!(!exported.contains("NotUsed"));

        let variant = if style == "mathbb" {
            "double-struck"
        } else {
            "bold"
        };
        assert_eq!(
            html.matches(&format!("mathvariant=\"{variant}\">F<"))
                .count(),
            2
        );
        pages.push(pdf);
    }
    assert!(pages[0] != pages[1], "a semantic edit must change the PDF");
    assert!(pages[0] == pages[2], "undo must restore the original PDF");
    assert!(
        pages[2] == pages[3],
        "a spelling change must preserve the PDF"
    );
    Ok(())
}
