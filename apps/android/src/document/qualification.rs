//! Runs the Android compiler, importer and exporters in a native test process.
//! The mobile verifier can stream both profiles over local adb standard input.
use super::*;
use crate::{host::Event, transfer};
use std::{env::var_os, fs, io::Read};

fn read_profile(mut stream: impl Read) -> notum_svg::Result<Vec<u8>> {
    let mut size = [0; 4];
    stream.read_exact(&mut size)?;
    let len = u32::from_le_bytes(size) as usize;
    if !(132..=16 << 20).contains(&len) {
        return Err("invalid ICC size".into());
    }
    let mut profile = vec![0; len];
    stream.read_exact(&mut profile)?;
    Ok(profile)
}

#[test]
fn profile_stream_rejects_truncated_and_oversized_frames() {
    assert!(read_profile(&132u32.to_le_bytes()[..]).is_err());
    assert!(read_profile(&u32::MAX.to_le_bytes()[..]).is_err());
    let mut frame = 132u32.to_le_bytes().to_vec();
    frame.extend([42; 132]);
    assert_eq!(read_profile(&frame[..]).unwrap(), [42; 132]);
}

fn revise(
    out: &Path,
    compiler: &mut Compiler,
    base: &Path,
    source: &str,
    original: &Document,
) -> notum_svg::Result<()> {
    let method = base.join("method.notum");
    let child = notum_assets::source(&method)?;
    let revision = child.replace("[@Smith_2020, p. 3]", "[@Jones]");
    let edited = source.replace(
        "Compare the columns",
        "Mobile citation [@Jones]. Compare the columns",
    );
    assert_ne!(child, revision);
    assert_ne!(source, edited);
    let original_pdf = original.export("pdf", 0)?;
    let build = |compiler: &mut Compiler, source: &str| {
        compiler
            .compile_in(source.into(), SourceKind::Notum, base)
            .result
    };
    fs::write(&method, &revision)?;
    let changed = build(compiler, &edited)?;
    let proof = changed.export("pdf", 0)?;
    assert_ne!(proof, original_pdf);
    fs::write(out.join("edited.pdf"), &proof)?;
    fs::write(
        out.join("edited.notum-project"),
        changed.package("main.notum")?,
    )?;
    fs::write(&method, r#"@include("missing.notum")"#)?;
    assert!(build(compiler, &edited).is_err());
    assert!(changed.package("main.notum").is_err());
    fs::write(&method, &revision)?;
    assert_eq!(build(compiler, &edited)?.export("pdf", 0)?, proof);
    fs::write(method, child)?;
    assert_eq!(build(compiler, source)?.export("pdf", 0)?, original_pdf);
    Ok(())
}

#[test]
#[ignore = "supply an archive, local ICC inputs and a new output directory"]
fn transfer_paper_for_review() -> notum_svg::Result<()> {
    let required = |name: &str| var_os(name).map(PathBuf::from).expect(name);
    let input = required("NOTUM_ANDROID_PAPER");
    let workflow = std::env::var("NOTUM_ANDROID_WORKFLOW").unwrap_or_else(|_| "paper".into());
    let out = required("NOTUM_ANDROID_OUTPUT");
    fs::create_dir(&out)?;
    let key = "3bd3cc45fc95413c8cce4407be783e32";
    let Event::Opened { uri, name, source } = transfer::import(&out, key, fs::File::open(&input)?)?
    else {
        panic!("Expected imported manuscript");
    };
    let base = transfer::path(&out, &uri).unwrap();
    let kind = SourceKind::for_path(Path::new(&name)).unwrap();
    let mut compiler = Compiler::new();
    let doc = compiler.compile_in(source.clone(), kind, &base).result?;
    let stem = Path::new(&name).file_stem().unwrap().to_str().unwrap();
    fs::write(
        out.join(format!("{stem}.notum-project")),
        doc.package(&name)?,
    )?;
    for ext in ["pdf", "html"] {
        fs::write(out.join(format!("{stem}.{ext}")), doc.export(ext, 0)?)?;
    }
    if workflow == "exchange" {
        assert!(source.contains("Mobile citation [@Jones]"));
        assert!(notum_assets::source(&base.join("method.notum"))?.contains("of [@Jones]"));
        // The same generation cannot be reused, or a damaged archive imported
        // over it. The active manuscript must remain available.
        assert!(transfer::import(&out, key, fs::File::open(&input)?).is_err());
        let mut corrupted = fs::read(&input)?;
        *corrupted.last_mut().unwrap() ^= 1;
        assert!(
            transfer::import(&out, "adc2615817414b62baf7d93fc5339741", &corrupted[..]).is_err()
        );
        assert_eq!(notum_assets::source(&base.join(&name))?, source);
    } else {
        let mut settings = Publication {
            approved: String::new(),
            title: if workflow == "portable" {
                "A clock for the sampling bench".into()
            } else {
                format!("Study & test <2026> / {workflow}")
            },
            condition: "Generic CMYK test".into(),
            bleed_mm: 3.,
            rgb: Vec::new(),
            cmyk: Vec::new(),
        };
        let mut profiles = vec!["ua1.pdf"];
        if var_os("NOTUM_ANDROID_UA_ONLY").is_none() {
            if var_os("NOTUM_ANDROID_STREAM_ICC").is_some() {
                let mut input = std::io::stdin().lock();
                settings.rgb = read_profile(&mut input)?;
                settings.cmyk = read_profile(input)?;
            } else {
                settings.rgb = fs::read(required("NOTUM_ANDROID_RGB"))?;
                settings.cmyk = fs::read(required("NOTUM_ANDROID_CMYK"))?;
            }
            profiles.extend(["a2u.pdf", "proof.pdf"]);
        }
        for ext in profiles {
            fs::write(
                out.join(format!("{stem}.{ext}")),
                doc.publish(ext, &settings)?,
            )?;
        }
        for page in 1..=doc.pages.len() {
            fs::write(
                out.join(format!("{stem}-{page}.png")),
                doc.export("png", page - 1)?,
            )?;
            fs::write(
                out.join(format!("notum-{page}.svg")),
                doc.export("svg", page - 1)?,
            )?;
        }
        if workflow == "portable" {
            fs::write(out.join("article.zip"), doc.export("article", 0)?)?;
            settings.approved = doc.review(&name)?;
            let rgb = std::mem::take(&mut settings.rgb);
            assert!(
                doc.requested(&name, &settings)
                    .unwrap_err()
                    .contains("RGB ICC")
            );
            settings.rgb = rgb;
            fs::write(out.join("requested.zip"), doc.requested(&name, &settings)?)?;
            fs::write(
                base.join(format!("{name}.settings.json")),
                br#"{"share":true,"version":1,"formats":["pdf"]}"#,
            )?;
            assert!(
                doc.requested(&name, &settings)
                    .unwrap_err()
                    .contains("settings changed")
            );
        }
        if workflow == "paper" {
            for template in notum_latex::Template::ALL {
                let target = template.name();
                fs::write(out.join(format!("{target}.zip")), doc.export(target, 0)?)?;
            }
            revise(&out, &mut compiler, &base, &source, &doc)?;
        }
    }
    fs::remove_dir_all(out.join("transfers"))?;
    Ok(())
}
