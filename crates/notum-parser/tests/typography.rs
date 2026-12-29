use notum_parser::{TextFace, parse_spanned};

#[test]
fn typed_page_settings_have_preserving_defaults() {
    let defaults = parse_spanned("@page(A4)\nExample").unwrap().paper;
    assert!(!defaults.headwords && !defaults.optical);
    assert_eq!(defaults.face, TextFace::Regular);
    assert!(defaults.features.is_empty() && defaults.language.is_none());

    let paper = parse_spanned(r#"@page(A4, face: italic, byline_face: bold, features: {liga: 0,kern: 1,ss01: 2}, headwords: auto, optical: on, language: "en-GB")
Example"#).unwrap().paper;
    assert!(paper.headwords && paper.optical);
    assert_eq!(paper.face, TextFace::Italic);
    assert_eq!(paper.byline_face, TextFace::Bold);
    assert_eq!(paper.features, ["liga=0", "kern=1", "ss01=2"]);
    assert_eq!(paper.language.as_deref(), Some("en-GB"));
}

#[test]
fn malformed_or_ambiguous_settings_fail_at_the_page_declaration() {
    for arg in [
        "face: unknown",
        "byline_face: 2",
        "optical: light",
        "headwords: yes",
        r#"language: "en_US""#,
        r#"language: "-ar""#,
    ] {
        let error = parse_spanned(&format!("\n@page(A4, {arg})\nExample")).unwrap_err();
        assert_eq!((error.line, error.column), (2, 1), "{arg}");
    }
}

#[test]
fn malformed_features_point_inside_the_authored_option() {
    for value in [
        "{lig: 1}",
        "{liga: yes}",
        "{liga: 1, liga: 0}",
        "{kern: 65536}",
        r#""liga=0""#,
    ] {
        let source = format!("\n@page(A4, features: {value})\nExample");
        let error = parse_spanned(&source).unwrap_err();
        let bad = &source[error.span];
        assert!(!bad.is_empty() && value.contains(bad), "{value}: {bad}");
    }
}
