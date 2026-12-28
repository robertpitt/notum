use notum_assets::{Package, pack, unpack};
use std::{collections::BTreeMap, fs, path::Path};

fn sample() -> Package {
    Package {
        root: "paper.notum".into(),
        files: BTreeMap::from([
            (
                "paper.notum".into(),
                b"@include(\"text/method.notum\")".to_vec(),
            ),
            (
                "text/method.notum".into(),
                "measuring α".as_bytes().to_vec(),
            ),
        ]),
    }
}

#[test]
fn bounded_checksummed_manifest_rejects_damage() {
    let original = sample();
    let bytes = original.encode().unwrap();
    assert_eq!(Package::decode(&bytes).unwrap(), original);
    assert_eq!(original.encode().unwrap(), bytes);
    for len in 0..bytes.len() {
        assert!(Package::decode(&bytes[..len]).is_err());
    }
    let mut mismatch = bytes.clone();
    let id = notum_fonts::bundle_fingerprint().unwrap().as_bytes();
    let start = bytes.windows(id.len()).position(|s| s == id).unwrap();
    mismatch[start] = b'x';
    assert!(
        Package::decode(&mismatch)
            .unwrap_err()
            .to_string()
            .contains("font set")
    );
    let mut corrupt = bytes.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    assert!(Package::decode(&corrupt).is_err());
    corrupt = bytes.clone();
    corrupt[..4].copy_from_slice(&u32::MAX.to_le_bytes());
    assert!(Package::decode(&corrupt).is_err());
    corrupt = bytes.clone();
    corrupt[4 + r#"{"version":"#.len()] = b'2';
    assert!(Package::decode(&corrupt).is_err());
    corrupt = bytes;
    corrupt.push(0);
    assert!(Package::decode(&corrupt).is_err());
}

#[test]
fn reject_names_that_could_change_meaning_on_another_system() {
    for path in [
        "../outside.notum",
        "a/../outside.notum",
        "/absolute.notum",
        ".env.notum",
        "a//b.notum",
        "COM1.csv",
        "con.txt.notum",
        "aux .bib",
        "a./b.csv",
        "x /b.csv",
        "a:b.csv",
        "C:\\test.notum",
        "evil.exe",
        "text/METHOD.notum",
        "paper.notum/also.notum",
        "TEXT/data.csv",
        "a\nb.notum",
        "LPT².csv",
    ] {
        let mut p = sample();
        p.files.insert(path.into(), vec![]);
        assert!(p.encode().is_err(), "{path:?}");
    }
    let mut p = sample();
    p.files.insert("café.csv".into(), vec![]);
    p.files.insert("cafe\u{301}.csv".into(), vec![]);
    assert!(p.validate().is_err());
}

#[test]
fn reject_missing_root_active_content_and_oversized_projects() {
    let mut p = sample();
    p.root = "absent.md".into();
    assert!(p.validate().is_err());
    for (file, bytes) in [
        (
            "x.svg",
            br#"<svg width="1" height="1"><script/></svg>"#.to_vec(),
        ),
        ("x.png", vec![1, 2, 3]),
        ("x.csv", vec![b'a'; (1 << 20) + 1]),
        ("x.notum", vec![255]),
        ("x.notum", vec![0]),
    ] {
        let mut p = sample();
        p.files.insert(file.into(), bytes);
        assert!(p.validate().is_err());
    }
    let mut p = sample();
    for i in 0..127 {
        p.files.insert(format!("{i}.csv"), vec![]);
    }
    assert!(p.validate().is_err());
}

#[test]
fn in_memory_root_wins_and_unpack_never_merges() {
    let dir = std::env::temp_dir().join(format!("notum-transfer-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let root = dir.join("paper.notum");
    fs::write(&root, b"disk").unwrap();
    let bytes = pack(&root, b"draft", std::slice::from_ref(&root)).unwrap();
    assert!(pack(&root, b"draft", &[dir.join("../private.csv")]).is_err());
    assert!(unpack(&bytes, &dir).is_err());
    assert_eq!(fs::read(&root).unwrap(), b"disk");
    let dest = dir.join("new");
    assert_eq!(fs::read(unpack(&bytes, &dest).unwrap()).unwrap(), b"draft");
    assert!(unpack(&bytes, &dest).is_err());
    let dest2 = dir.join("second");
    let nested = sample().encode().unwrap();
    assert!(unpack(&nested[..nested.len() - 1], &dest2).is_err());
    assert!(!dest2.exists());
    let extracted = unpack(&nested, &dest2).unwrap();
    assert!(extracted.ends_with(Path::new("second/paper.notum")));
    assert!(dest2.join("text/method.notum").is_file());
    fs::remove_dir_all(dir).unwrap();
}
