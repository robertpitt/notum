use notum_syntax::highlight::{Ink, runs};

#[test]
fn runs_are_ordered_and_name_the_parts_of_a_command() {
    let source = "// Café\n@table(caption: \"Tea\", padding: 4pt) {\n    A | B\n}\n@for i in 0..3 { ${i} }\n@style(x) { size: 9pt }";
    let found = runs(source);
    assert!(found.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    assert!(found.iter().all(|(r, _)| source.get(r.clone()).is_some()));
    for (text, ink) in [
        ("// Café", Ink::Comment),
        ("table", Ink::Command),
        ("caption", Ink::Field),
        ("\"Tea\"", Ink::String),
        ("for", Ink::Keyword),
        ("size", Ink::Field),
    ] {
        assert!(
            found
                .iter()
                .any(|(r, i)| &source[r.clone()] == text && *i == ink),
            "{text}"
        );
    }
    assert!(runs("").is_empty());
}

#[test]
fn shortcuts_are_marked_but_code_and_mathematics_are_left_alone() {
    let source = "# Tea {#tea}\n- Pour **hot** water\n  2. See [#tea], \\*not this\\* or $a * b$\n1998 was dry.\n@draw { @circle((0,0), 4, fill: \"#FFD27A\") }";
    let found = runs(source);
    assert!(found.windows(2).all(|w| w[0].0.end <= w[1].0.start));
    let marks: Vec<_> = found
        .iter()
        .map(|(r, ink)| (&source[r.clone()], *ink))
        .collect();
    for expected in [
        ("#", Ink::Keyword),
        ("Tea", Ink::Heading),
        ("#tea", Ink::Variable),
        ("-", Ink::Keyword),
        ("**", Ink::Keyword),
        ("2.", Ink::Keyword),
        ("\"#FFD27A\"", Ink::String),
    ] {
        assert!(marks.contains(&expected), "{expected:?} in {marks:?}");
    }
    // The multiplication sign belongs to the mathematics around it.
    let stars = marks
        .iter()
        .filter(|(text, ink)| text.starts_with('*') && *ink == Ink::Keyword);
    assert_eq!(stars.count(), 2);
    assert!(!marks.iter().any(|m| m.0.starts_with("1998")));
}

#[test]
fn explicit_code_language_highlights_the_fenced_body_only_for_notum() {
    for language in ["notum", "rust"] {
        let src = format!("@code(language: {language})\n```\n@paragraph {{\n```");
        let at = src.find("paragraph").unwrap();
        let found = runs(&src);
        assert!(found.iter().any(|(range, ink)| range.contains(&at)
            && *ink
                == if language == "notum" {
                    Ink::Command
                } else {
                    Ink::String
                }));
        assert_eq!(
            found.iter().filter(|(_, ink)| *ink == Ink::Fence).count(),
            2
        );
    }
}
