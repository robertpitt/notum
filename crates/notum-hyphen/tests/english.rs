use notum_hyphen::breaks;

#[test]
fn overlapping_patterns_and_word_boundaries_preserve_case_offsets() {
    let mut out = Vec::new();
    for (word, expected) in [
        ("inflection", &[2, 6][..]),
        ("TEChnology", &[4, 7]),
        ("scientific", &[3, 5]),
        ("DEMONSTRATION", &[5, 9]),
        ("robot", &[2]),
        ("table", &[]),
    ] {
        breaks(word, &mut out);
        assert_eq!(out, expected, "{word}");
    }
}

#[test]
fn exceptions_override_patterns_and_obey_both_minima() {
    // Dictionary spellings include acad-e-my, a-peri-odic and process.
    let mut out = Vec::new();
    breaks("Academy", &mut out);
    assert_eq!(out, [4]);
    breaks("APERIODIC", &mut out);
    assert_eq!(out, [5]);
    breaks("process", &mut out);
    assert!(out.is_empty());
}

#[test]
fn capitalized_dictionary_entries_are_not_lowercase_exceptions() {
    // "Alex-an-der" is stored with a capital A in the original data.
    // The old matcher looked up the lowercase key, so only patterns apply.
    for word in ["Alexander", "alexander", "ALEXANDER"] {
        let mut out = Vec::new();
        breaks(word, &mut out);
        assert_eq!(out, [6]);
    }
}

#[test]
fn unsupported_or_short_words_clear_previous_output() {
    for word in [
        "",
        "able",
        "alpha2",
        "caféine",
        "self-test",
        "soft\u{ad}hyphen",
    ] {
        let mut out = vec![3];
        breaks(word, &mut out);
        assert!(out.is_empty(), "{word}");
    }
}

#[test]
fn long_words_keep_all_breaks_in_order() {
    let mut out = Vec::new();
    for n in [49, 50, 512] {
        let word = format!("{}demonstration", "z".repeat(n));
        breaks(&word, &mut out);
        assert!(out.ends_with(&[n + 5, n + 9]));
        assert!(out.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
