use notum_fonts::{FontSet, ShapeCache, load, math_face, text_faces};
use std::{borrow::Cow, path::Path};

#[test]
fn test_shape_plans_match_fresh_sessions_across_runs() -> Result<(), Box<dyn std::error::Error>> {
    // -- Setup & Fixtures
    let data = text_faces(Path::new(""))?;
    let set = FontSet::from_bytes(&data)?;
    let mut shared = set.session()?;

    // -- Exec & Check
    for (face, text, language, features) in [
        (0, "office", Some("en"), &[][..]),
        (0, "efficient", Some("en"), &[]),
        (0, "19.2", Some("en"), &[]),
        (0, "office", Some("en"), &["liga=0"]),
        (1, "AV", None, &["kern=0"]),
        (0, "file", Some("tr"), &[]),
        (0, "تحضير 12", Some("ar"), &[]),
        (0, "中文", Some("zh-Hans"), &[]),
        (0, "office", Some("en"), &[]),
    ] {
        let mut fresh = set.session()?;
        let settings: Vec<_> = features.iter().map(|s| s.to_string()).collect();
        for session in [&mut shared, &mut fresh] {
            session.set_language(language)?;
            session.set_features(&settings)?;
        }
        assert_eq!(
            shared.word(face, text, 11.)?,
            fresh.word(face, text, 11.)?,
            "{text}"
        );
    }
    Ok(())
}

#[test]
fn bundled_faces_borrow_bytes_and_equivalent_overrides_reuse_shaping() {
    let bundled = Path::new("");
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let data = text_faces(bundled).unwrap();
    let local = text_faces(&assets).unwrap();
    assert!(std::ptr::eq(data[0].as_ref(), notum_fonts::regular_face()));
    let again = text_faces(bundled).unwrap();
    for (a, b) in data.iter().rev().zip(again.iter().rev()).take(2) {
        assert!(std::ptr::eq(a.as_ref(), b.as_ref()));
    }
    assert!(
        data[..3]
            .iter()
            .chain(&data[data.len() - 2..])
            .all(|face| matches!(face, Cow::Borrowed(_)))
    );
    assert!(local[..3].iter().all(|face| matches!(face, Cow::Owned(_))));
    assert_eq!(local, data);
    let math = math_face(bundled).unwrap();
    let override_math = math_face(&assets).unwrap();
    assert!(matches!(math, Cow::Borrowed(_)));
    assert!(matches!(override_math, Cow::Owned(_)));
    assert_eq!(math, override_math);

    let empty = ShapeCache::default();
    let first = FontSet::from_bytes(&data).unwrap();
    let mut original = first.cached_session(Some(&empty), &[]).unwrap();
    let word = original.word(0, "café", 12.).unwrap();
    let cache = original.into_cache();
    let second = FontSet::from_bytes(&local).unwrap();
    let mut next = second.cached_session(Some(&cache), &[]).unwrap();
    assert_eq!(next.word(0, "café", 12.).unwrap(), word);
    assert_eq!(next.into_cache().stats().reused, 1);
}

#[test]
fn a_hit_requires_matching_face_size_language_features_and_bytes() {
    let mut data = load(Path::new("")).unwrap();
    let set = FontSet::new(&data).unwrap();
    let empty = ShapeCache::default();
    let mut original = set.cached_session(Some(&empty), &[]).unwrap();
    original.set_language(Some("fr")).unwrap();
    let word = original.word(0, "office", 10.).unwrap();
    let accent = original.word(2, "Écart", 11.).unwrap();
    original.word(0, "unused", 10.).unwrap();
    let original = original.into_cache();
    assert_eq!(original.stats().shaped, 3);
    let mut next = set.cached_session(Some(&original), &[]).unwrap();
    next.set_language(Some("fr")).unwrap();
    assert_eq!(next.word(0, "office", 10.).unwrap(), word);
    assert_eq!(next.word(2, "Écart", 11.).unwrap(), accent);
    let mut clean = set.session().unwrap();
    clean.set_language(Some("fr")).unwrap();
    clean.word(0, "office", 10.).unwrap();
    clean.word(2, "Écart", 11.).unwrap();
    assert_eq!(next.paths(), clean.paths());
    // The second call this revision is local. It must not count as a new hit.
    assert_eq!(next.word(0, "office", 10.).unwrap(), word);
    next.word(1, "office", 10.).unwrap();
    next.word(0, "office", 11.).unwrap();
    next.set_language(Some("en")).unwrap();
    next.word(0, "office", 10.).unwrap();
    let stats = next.into_cache().stats();
    assert_eq!((stats.reused, stats.shaped, stats.retained), (2, 3, 5));

    let mut features = set
        .cached_session(Some(&original), &["liga=0".into()])
        .unwrap();
    features.set_language(Some("fr")).unwrap();
    assert_ne!(features.word(0, "office", 10.).unwrap(), word);
    assert_eq!(features.into_cache().stats().reused, 0);
    data.swap(0, 1);
    let changed = FontSet::new(&data).unwrap();
    let mut fonts = changed.cached_session(Some(&original), &[]).unwrap();
    fonts.set_language(Some("fr")).unwrap();
    assert_ne!(fonts.word(0, "office", 10.).unwrap(), word);
    assert_eq!(fonts.into_cache().stats().reused, 0);
}

#[test]
fn high_cardinality_document_bounds_retained_payload_and_releases_unused_runs() {
    let data = load(Path::new("")).unwrap();
    let set = FontSet::new(&data).unwrap();
    let empty = ShapeCache::default();
    let mut fonts = set.cached_session(Some(&empty), &[]).unwrap();
    for n in 0..10_000 {
        fonts.word(0, &format!("token-{n}"), 10.).unwrap();
    }
    let many = fonts.into_cache();
    assert_eq!(many.stats().shaped, 10_000);
    assert!(many.stats().payload_bytes <= 4 << 20);
    assert!((1..=8192).contains(&many.stats().retained));
    let mut short = set.cached_session(Some(&many), &[]).unwrap();
    short.word(0, "token-0", 10.).unwrap();
    let short = short.into_cache();
    assert_eq!(short.stats().reused, 1);
    assert_eq!(short.stats().retained, 1);
    let mut restored = set.cached_session(Some(&short), &[]).unwrap();
    restored.word(0, "token-1", 10.).unwrap();
    assert_eq!(restored.into_cache().stats().shaped, 1);
}

#[test]
fn registered_families_are_independent_of_bundled_selections() {
    use notum_fonts::{family_faces, family_math};
    use std::fs;
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join(format!("family-test-{}", std::process::id()));
    let dir = root.join("press");
    fs::create_dir_all(&dir).unwrap();
    let bundled = family_faces(Path::new(""), "pagella").unwrap();
    for (file, bytes) in ["regular.otf", "bold.otf", "italic.otf"]
        .iter()
        .zip(&bundled)
    {
        fs::write(dir.join(file), bytes).unwrap();
    }
    let chosen = family_faces(&root, "press").unwrap();
    assert_eq!(chosen[..3], bundled[..3]);
    assert!(family_math(&root, "press").is_err());
    assert!(family_faces(&root, "../press").is_err());
    let file = dir.join("math.otf");
    fs::write(&file, &bundled[0]).unwrap();
    assert!(family_math(&root, "press").is_err());
    let math = family_math(&root, "latin-modern").unwrap();
    fs::write(&file, &math).unwrap();
    assert!(family_math(&root, "press").unwrap() == math);
    fs::remove_dir_all(root).unwrap();
}
