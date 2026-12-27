use notum_latex::{Options, Project, Result, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn article(src: &str) -> Result<Project> {
    let paper = parse_spanned(src)?.paper;
    export(&paper, Path::new("."), Options::default())
}

#[test]
fn resolves_crossrefs_protects_initials_and_keeps_titles_editable() -> Result<()> {
    let p = article(
        r#"@sources {
@string{prefix="Lab "}
@article{a,author={Müller, Émilie and de la Cruz, José and {Acme Inc.}}, date={2024-04-29}, journaltitle={Take & Test}, title=prefix # {β and $x_1^2$ for {DNA} in café}, doi={10.1234/a_b}, pages={12–18}, volume={3}}
@inproceedings{b, author={Garc{\'i}a, Álvaro}, title={Another study}, crossref={p}}
@proceedings{p,title={Scientific Record}, publisher={Press},year=2022}
}
Study [@a, p. 12] and [@b].
@bibliography(style: ieee)"#,
    )?;
    assert!(p.source.contains(r"\citep[p.~12]{a}"));
    assert!(p.source.contains(r"\bibliographystyle{IEEEtran}"));
    let bib = std::str::from_utf8(&p.files["references.bib"])?;
    for expected in [
        r"year = {2024}",
        r"journal = {Take \& Test}",
        r"pages = {12--18}",
        r"booktitle = {Scientific Record}",
        r"Lab {\ensuremath{\beta}} and {$x_{1}^{2}$} for {DNA}",
        r"url = {https://doi.org/10.1234/a_b}",
        r"{\relax É}milie",
    ] {
        assert!(bib.contains(expected), "{expected}: {bib}");
    }
    assert!(!bib.contains("crossref") && !bib.contains("@proceedings"));
    Ok(())
}

#[test]
fn multilingual_cited_records_trigger_fonts_and_apa_style_selection() -> Result<()> {
    let p = article(
        r#"@sources {
@book{a, author={{王明} and García, José}, title={汉字 β 40%}, publisher={جامعة}, year=2022, url={https://example.org/?p=20%25&q=a_b#hi}}
}
See [@a].
@bibliography(style: apa)"#,
    )?;
    assert!(p.source.contains(r"\bibliographystyle{apacite}"));
    assert!(p.source.contains(r"\usepackage[natbibapa]{apacite}"));
    assert!(p.source.contains(r"\bibliographystyle{plainnat}"));
    assert!(p.files.contains_key("NotumHan-Regular.ttf"));
    assert!(p.files.contains_key("NotumArabic-Regular.ttf"));
    let bib = std::str::from_utf8(&p.files["references.bib"])?;
    for expected in [
        r"\NotumHan{王明}",
        r"\NotumArabic{جامعة}",
        r"40\%",
        r"https://example.org/?p=20%25&q=a_b#hi",
    ] {
        assert!(bib.contains(expected), "{expected}: {bib}");
    }
    Ok(())
}

#[test]
fn rejects_executable_math_and_local_bibliography_links() {
    for field in [
        r"title={Before $\input{local}$}",
        r"title={Manual}, url={file:///private/local}",
        r"title={Manual}, url={https://example.org/^^5cinput}",
    ] {
        let src = format!(
            "@sources {{\n@book{{a, author={{Doe, Jane}}, {field}, year=2024}}\n}}\nSee [@a].\n@bibliography"
        );
        let err = article(&src).err().expect("unsafe entry must fail");
        assert!(err.to_string().contains("bibliography record a"), "{err}");
    }
}
