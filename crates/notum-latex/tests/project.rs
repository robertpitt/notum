use notum_latex::{Options, Project, export};
use notum_parser::parse_spanned;
use std::path::Path;

fn article(src: &str) -> Project {
    let paper = parse_spanned(src).unwrap().paper;
    export(&paper, Path::new("."), Options::default()).unwrap()
}

#[test]
fn archive_is_reproducible_and_only_contains_project_files() {
    let mut p = article(
        r#"@sources {
@book{abc, title={The Manual}, author={Peterson, A.}, file={/private/research.pdf}, publisher={Books}, year=2018}
@book{beta, title={An Article}, author={Smith, B.}, publisher={Press}, year=2020}
}
See [@abc; @beta].
@bibliography(style: apa)"#,
    );
    assert!(p.source.contains(r"\citep{abc,beta}"));
    assert!(p.source.contains(r"\bibliographystyle{plainnat}"));
    let bib = std::str::from_utf8(&p.files["references.bib"]).unwrap();
    assert!(bib.contains("The Manual") && !bib.contains("/private"));
    let bytes = p.zip().unwrap();
    assert_eq!(bytes, p.zip().unwrap());
    let mut offset = 0;
    for (name, data) in [
        ("main.tex", p.source.as_bytes()),
        ("references.bib", bib.as_bytes()),
    ] {
        let header = &bytes[offset..offset + 30];
        assert_eq!(&header[..4], b"PK\x03\x04");
        assert_eq!(&header[14..18], &crc32fast::hash(data).to_le_bytes());
        assert_eq!(&header[18..22], &(data.len() as u32).to_le_bytes());
        offset += 30;
        assert_eq!(&bytes[offset..offset + name.len()], name.as_bytes());
        offset += name.len();
        assert_eq!(&bytes[offset..offset + data.len()], data);
        offset += data.len();
    }
    assert_eq!(&bytes[offset..offset + 4], b"PK\x01\x02");
    let end = &bytes[bytes.len() - 22..];
    assert_eq!(&end[..4], b"PK\x05\x06");
    assert_eq!(&end[10..12], &[2, 0]);
    assert_eq!(&end[16..20], &(offset as u32).to_le_bytes());
    p.files.insert("../unsafe".into(), Vec::new());
    assert!(p.zip().is_err());
}

#[test]
fn unicode_text_is_preserved_and_font_coverage_flagged() {
    let p = article("Snowman ☃");
    assert!(p.source.contains("Snowman ☃"));
    assert!(p.source.contains("font coverage"));
    assert!(p.warnings.iter().any(|w| w.contains("font coverage")));
}
