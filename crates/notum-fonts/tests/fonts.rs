use notum_fonts::{FontError, FontSet, Outline};
use ttf_parser::OutlineBuilder;

#[test]
fn rejects_corrupt_bytes_before_shaping() {
    let data = [vec![1, 2, 3]];
    assert!(matches!(
        FontSet::new(&data),
        Err(FontError::InvalidFont { index: 0, .. })
    ));
}

#[test]
fn invalid_indices_return_an_error_without_mutating_the_cache() {
    let set = FontSet::new(&[]).unwrap();
    let mut fonts = set.session().unwrap();
    assert!(matches!(
        fonts.word(42, "hello", 10.),
        Err(FontError::InvalidIndex(42))
    ));
    assert!(fonts.paths().is_empty());
}

#[test]
fn emits_exact_svg_outline_commands_for_all_curve_types() {
    let mut path = Outline::default();
    path.move_to(-5., 3.);
    path.line_to(3., 4.);
    path.quad_to(1., 2., 3., 4.);
    path.curve_to(1., 2., 3., 4., 5., 6.5);
    path.close();
    assert_eq!(path.0, "M-5 3L3 4Q1 2 3 4C1 2 3 4 5 6.5Z");
}

#[test]
fn positioned_clusters_recover_ligatures_accents_and_italics() {
    let data = notum_fonts::load(std::path::Path::new("")).unwrap();
    let set = FontSet::new(&data).unwrap();
    let mut fonts = set.session().unwrap();
    for (face, word) in [(0, "office"), (2, "Écart"), (0, "e\u{301}")] {
        let src = format!("à {word}");
        let run = fonts.shape(face, word, 3, 10., Some("fr"), &[]).unwrap();
        assert!((run.width - fonts.word(face, word, 10.).unwrap().0).abs() < 0.001);
        let mut spans = run
            .glyphs
            .iter()
            .map(|g| {
                assert_eq!(g.face, face);
                g.source.clone()
            })
            .collect::<Vec<_>>();
        spans.dedup();
        assert_eq!(spans.into_iter().map(|r| &src[r]).collect::<String>(), word);
        if face == 0 {
            assert!(run.glyphs.len() < word.chars().count());
        }
        if word == "office" {
            let disabled = fonts.shape(face, word, 3, 10., None, &["liga=0"]).unwrap();
            assert!(disabled.glyphs.len() > run.glyphs.len());
        }
    }
    assert_eq!(
        notum_fonts::visual_order(&["words", "שלום", "עולם"]),
        [0, 2, 1]
    );
}

#[test]
fn rtl_clusters_recover_the_authored_word_and_wrap_in_paragraph_order() {
    let data = notum_fonts::load(std::path::Path::new("")).unwrap();
    let set = FontSet::new(&data).unwrap();
    let fonts = set.session().unwrap();
    let text = "تحضير";
    let word = fonts.shape(0, text, 0, 10., Some("ar"), &[]).unwrap();
    assert!(word.glyphs.iter().all(|g| g.face >= 3 && g.id != 0));
    let mut ranges: Vec<_> = word.glyphs.iter().map(|g| g.source.clone()).collect();
    assert!(ranges.windows(2).all(|r| r[0].start >= r[1].start));
    ranges.reverse();
    ranges.dedup();
    assert_eq!(
        ranges
            .into_iter()
            .map(|range| &text[range])
            .collect::<String>(),
        text
    );
    // At least one letter must connect to its neighbour.
    let isolated: Vec<_> = text
        .chars()
        .flat_map(|ch| {
            fonts
                .shape(0, &ch.to_string(), 0, 10., Some("ar"), &[])
                .unwrap()
                .glyphs
        })
        .map(|g| g.id)
        .collect();
    assert_ne!(
        isolated,
        word.glyphs.iter().rev().map(|g| g.id).collect::<Vec<_>>()
    );
    let order = notum_fonts::ParagraphOrder::new(["دقائق", "12", "A", "B", "السلطة"].into_iter());
    assert!(order.rtl());
    assert_eq!(order.line(1, 4), [3, 1, 2, 0]);
}
