use base64::{Engine as _, engine::general_purpose::STANDARD};
use notum_assets::{bibliography, figure};
use std::path::Path;
fn svg(body: &str) -> String {
    format!(
        "data:image/svg+xml;base64,{}",
        STANDARD.encode(format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="20">{body}</svg>"#
        ))
    )
}
#[test]
fn reject_active_artwork_and_malformed_rasters() {
    for body in [
        r#"<script>bad</script>"#,
        r#"<path onclick="bad"/>"#,
        r#"<image href="file:/x"/>"#,
        r#"<rect fill="url(a)"/>"#,
        r#"<g style="bad"/>"#,
        r#"<g xmlns="urn:test"/>"#,
    ] {
        assert!(figure(Path::new("."), &svg(body)).is_err(), "{body}");
    }
    for bytes in ["data:image/png;base64,!", "data:image/png;base64,AAAA"] {
        assert!(figure(Path::new("."), bytes).is_err());
    }
    let png =
        STANDARD.encode(b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR\xff\xff\xff\xff\xff\xff\xff\xff");
    let e = figure(Path::new("."), &format!("data:image/png;base64,{png}"))
        .err()
        .unwrap();
    assert!(e.to_string().contains("dimensions"));
}
#[test]
fn preserve_safe_labels_in_svg_and_logical_uri() {
    let uri = svg(r#"<text x="3" y="10">A &amp; B</text>"#);
    let f = figure(Path::new("."), &uri).unwrap();
    assert_eq!(f.uri, uri);
    let labels = f.svg.unwrap();
    assert!(labels.contains("A &amp; B") && labels.contains("<path"));
    assert_eq!((f.width, f.height), (30., 20.));
}
#[test]
fn restrict_bib_to_regular_files_inside_project() {
    let dir = std::env::temp_dir().join(format!("notum-bib-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("a.bib"), "hello").unwrap();
    assert_eq!(bibliography(&dir, "a.bib").unwrap(), "hello");
    assert!(bibliography(&dir.join("sub"), "../a.bib").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&dir, dir.join("sub/out")).unwrap();
        assert!(bibliography(&dir.join("sub"), "out/a.bib").is_err());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn extensionless_artwork_uses_the_same_limits_and_checks() {
    use std::fs;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../target/notum-figures-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let raster = tiny_skia::Pixmap::new(5, 4).unwrap().encode_png().unwrap();
    fs::write(dir.join("icon"), &raster).unwrap();
    let image = figure(&dir, "icon").unwrap();
    assert_eq!((image.width, image.height), (5., 4.));
    assert!(image.uri.starts_with("data:image/png;"));
    let icon = svg(r#"<rect width="20" height="10"/>"#);
    fs::write(
        dir.join("vector"),
        STANDARD.decode(icon.split_once(',').unwrap().1).unwrap(),
    )
    .unwrap();
    assert_eq!(figure(&dir, "vector").unwrap().uri, icon);
    fs::write(dir.join("unsafe"), b"<svg><script/></svg>").unwrap();
    fs::write(dir.join("oversize"), vec![b'x'; (1 << 20) + 1]).unwrap();
    fs::write(dir.join("bad.jpg"), raster).unwrap();
    for name in ["unsafe", "oversize", "bad.jpg", "../icon"] {
        assert!(figure(&dir, name).is_err(), "{name}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("icon"), dir.join("link")).unwrap();
        assert!(figure(&dir, "link").is_err());
    }
    fs::remove_dir_all(dir).unwrap();
}
