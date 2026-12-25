use notum_citations::resolve;
use notum_parser::parse;

// Two Crossref records, two same-year books using both spellings of the
// accent and one URL-only source without author or date.
const BIB: &str = include_str!("fixtures/export.bib");

#[test]
fn crossref_fields_accents_and_missing_metadata_in_both_styles() {
    let paper = parse("@sources(\"works.bib\")\nSee [@Knuth_1984, p. 99], [@beta; @alpha], [@notes] and [@Virgilio_2020].\n@bibliography").unwrap();
    for style in ["ieee", "apa"] {
        let refs = resolve(&paper.blocks, BIB, style).unwrap();
        let keys: Vec<_> = refs.entries.iter().map(|(key, _)| key.as_str()).collect();
        let entry = |k: &str| {
            refs.entries
                .iter()
                .find(|(key, _)| key == k)
                .unwrap()
                .1
                .as_str()
        };
        assert!(entry("Knuth_1984").contains("10.1093/comjnl/27.2.97"));
        assert!(entry("Knuth_1984").contains("97–111"));
        assert!(entry("Virgilio_2020").contains("10.1093/nar/gkaa1109"));
        assert!(entry("notes").contains("https://example.org/notes"));
        assert!(entry("alpha").contains("García"));
        assert!(entry("beta").contains("García"));
        if style == "ieee" {
            assert_eq!(
                keys,
                ["Knuth_1984", "beta", "alpha", "notes", "Virgilio_2020"]
            );
            assert_eq!(refs.citations, ["[1, p. 99]", "[2], [3]", "[4]", "[5]"]);
        } else {
            assert_eq!(
                keys,
                ["notes", "alpha", "beta", "Knuth_1984", "Virgilio_2020"]
            );
            assert_eq!(
                refs.citations,
                [
                    "(Knuth, 1984, p. 99)",
                    "(García, 2021a; 2021b)",
                    "(Field Notes, n.d.)",
                    "(Virgilio et al., 2020)"
                ]
            );
            assert!(entry("alpha").contains("2021a"));
            assert!(entry("beta").contains("2021b"));
            assert_eq!(refs.parts[1][0].0, 1);
            assert_eq!(refs.parts[1][1].0, 0);
        }
    }
}

#[test]
fn inserting_a_citation_changes_numbers_but_preserves_apa_suffixes_and_locators() {
    for early in ["", "First [@alpha].\n\n"] {
        let paper = parse(&format!(
            "@sources(\"works.bib\")\n{early}See [@beta, p. 9] and [@alpha].\n@bibliography"
        ))
        .unwrap();
        for (style, label) in [
            ("apa", "(García, 2021b, p. 9)"),
            (
                "ieee",
                if early.is_empty() {
                    "[1, p. 9]"
                } else {
                    "[2, p. 9]"
                },
            ),
        ] {
            let refs = resolve(&paper.blocks, BIB, style).unwrap();
            let i = refs.citations.len() - 2;
            assert_eq!(refs.citations[i], label);
            assert_eq!(refs.occurrences[i].targets[refs.parts[i][0].0].key, "beta");
            assert_eq!(refs.occurrences.len(), refs.citations.len());
        }
    }
}

#[test]
fn bad_records_do_not_generate_blank_or_ambiguous_entries() {
    let paper = parse("@sources(\"works.bib\")\nSee [@a].\n@bibliography").unwrap();
    for (bib, message) in [
        ("@misc{a,}", "no printable information for a"),
        (
            "@book{a,title={A}}\n@book{a,title={B}}",
            "bibliography line 2, column 1: duplicate key",
        ),
        (
            "@book{a,\n title={Å}",
            "bibliography line 2, column 11: expected comma",
        ),
        (
            "@book{a,title={A},\n year={notadate}}",
            "bibliography line 2, column 8: wrong number of digits",
        ),
    ] {
        for style in ["apa", "ieee"] {
            let error = resolve(&paper.blocks, bib, style)
                .err()
                .expect("invalid entry accepted");
            assert!(error.to_string().contains(message), "{error}");
        }
    }
}

#[test]
fn multilingual_entries_use_original_title_case_and_style_locale() {
    let bib = r#"
@book{g, author={Müller, Änne}, title={Die Kleine Küche}, langid={german}, publisher={Ost}, year={2024}, edition={2}}
@book{f, author={Durand, Zoë}, title={La Seine à Paris}, language={french}, publisher={Nord}, year={2025}, edition={3}}
@book{j, author={Tanaka, Yuki}, title={日本の食卓}, langid={japanese}, publisher={南}, year={2020}}
"#;
    let paper = parse("@sources(\"works.bib\")\nSee [@g, p. 12], [@f, p. 5], [@j].\n@bibliography")
        .unwrap();
    // These golden results were captured using the complete Hayagriva archive.
    let ieee = resolve(&paper.blocks, bib, "ieee").unwrap();
    assert_eq!(ieee.citations, ["[1, p. 12]", "[2, p. 5]", "[3]"]);
    assert_eq!(
        ieee.entries[0].1,
        "[1] Ä. Müller, Die Kleine Küche, 2nd ed. Ost, 2024."
    );
    assert_eq!(
        ieee.entries[1].1,
        "[2] Z. Durand, La Seine à Paris, 3rd ed. Nord, 2025."
    );
    assert_eq!(ieee.entries[2].1, "[3] Y. Tanaka, 日本の食卓. 南, 2020.");

    let apa = resolve(&paper.blocks, bib, "apa").unwrap();
    assert_eq!(
        apa.citations,
        [
            "(Müller, 2024, p. 12)",
            "(Durand, 2025, p. 5)",
            "(Tanaka, 2020)"
        ]
    );
    assert_eq!(
        apa.entries[0].1,
        "Durand, Z. (2025). La Seine à Paris (3rd ed.). Nord."
    );
    assert_eq!(
        apa.entries[1].1,
        "Müller, Ä. (2024). Die Kleine Küche (2nd ed.). Ost."
    );
    assert_eq!(apa.entries[2].1, "Tanaka, Y. (2020). 日本の食卓. 南.");
}
