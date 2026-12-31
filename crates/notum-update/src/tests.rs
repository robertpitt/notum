use super::*;
use manifest::digest;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::{fs, path::PathBuf};

const HOST: &str = "x86_64-unknown-linux-gnu";

struct Signed {
    json: Vec<u8>,
    sig: Vec<u8>,
    key: [u8; 32],
    bytes: Vec<u8>,
}

impl Signed {
    fn new(version: &str, host: &str, bytes: Vec<u8>) -> Self {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let json = serde_json::to_vec(&serde_json::json!({
            "format": 1, "channel": "stable", "version": version,
            "platforms": { (host): {"sha256":digest(&bytes), "size":bytes.len()} }
        }))
        .unwrap();
        Self {
            sig: pair.sign(&json).as_ref().to_vec(),
            json,
            key: pair.public_key().as_ref().try_into().unwrap(),
            bytes,
        }
    }

    fn run(&self, exe: &Path, host: &str, current: &str, action: Action<'_>) -> Result<String> {
        execute(
            action,
            exe,
            stable(current)?,
            host,
            &self.key,
            |url, limit| {
                let base = match action {
                    Action::Update(Some(pin)) => format!("{REPO}/download/v{pin}"),
                    Action::Update(None) | Action::Check => format!("{REPO}/latest/download"),
                    Action::Rollback => panic!("rollback must be offline"),
                };
                if url == format!("{base}/update.json") {
                    return Ok(self.json.clone());
                }
                if url == format!("{base}/update.json.sig") {
                    return Ok(self.sig.clone());
                }
                assert!(matches!(action, Action::Update(_)));
                let v = manifest::verify(&self.json, &self.sig, &self.key, host)?.version;
                let suffix = if host.ends_with("msvc") {
                    "zip"
                } else {
                    "tar.gz"
                };
                assert_eq!(
                    url,
                    format!("{REPO}/download/v{v}/notum-{v}-{host}.{suffix}")
                );
                assert_eq!(limit, self.bytes.len() as u64);
                Ok(self.bytes.clone())
            },
        )
    }
}

#[test]
fn check_is_read_only_and_authenticates_before_parsing() {
    let mut signed = Signed::new("1.0.10", HOST, vec![1]);
    let check = |s: &Signed| s.run(Path::new("missing"), HOST, "1.0.9", Action::Check);
    assert!(check(&signed).unwrap().contains("available"));
    assert!(
        manifest::verify(
            &signed.json,
            &signed.sig,
            &manifest::public_key(KEY).unwrap(),
            HOST
        )
        .is_err()
    );
    assert!(manifest::verify(&signed.json, &signed.sig, &signed.key, "other").is_err());
    signed.json[0] ^= 1;
    assert!(
        check(&signed)
            .unwrap_err()
            .to_string()
            .contains("signature")
    );
    for v in [
        "1.0.0-beta",
        "1.0.0+build",
        "0.2",
        "v0.2.1",
        "../2",
        "01.0.0",
    ] {
        assert!(stable(v).is_err());
    }
}

fn scratch() -> tempfile::TempDir {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../build");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("update test ")
        .tempdir_in(base)
        .unwrap()
}

// On Linux a concurrent fork can keep another test's lock or writable
// launcher open until exec. Serialize only fixtures that launch processes.
fn installation_fixture() -> (std::sync::MutexGuard<'static, ()>, tempfile::TempDir) {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let guard = LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    (guard, scratch())
}

#[test]
fn windows_zip_extracts_only_inside_the_expected_package() {
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    let host = "x86_64-pc-windows-msvc";
    let root = format!("notum-1.0.0-{host}");
    let temp = scratch();
    let staging = temp.path().join("staging");
    let extract = |name: &str| {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(name, SimpleFileOptions::default()).unwrap();
        zip.write_all(b"test").unwrap();
        let data = zip.finish().unwrap().into_inner();
        archive::unpack(&data, &staging, &root, host)
    };
    extract(&format!("{root}/bin/notum.exe")).unwrap();
    assert_eq!(fs::read(staging.join("bin/notum.exe")).unwrap(), b"test");
    for path in [
        "other/file",
        &format!("{root}/../escape"),
        &format!("{root}/file:stream"),
    ] {
        assert!(extract(path).is_err());
    }
    assert!(!temp.path().join("escape").exists());
}

fn layout(root: &Path, host: &str, version: &str) -> (PathBuf, PathBuf) {
    let name = format!("notum-{version}-{host}");
    let (package, launcher, script) = if host.ends_with("msvc") {
        (
            root.join(&name),
            root.join("bin/notum.cmd"),
            format!(
                "@rem Managed by the Notum installer\r\n@echo off\r\n\"%~dp0..\\{name}\\notum.exe\" %*\r\n"
            ),
        )
    } else {
        (
            root.join("share/notum").join(&name),
            root.join("bin/notum"),
            format!(
                "#!/bin/sh\n# Managed by the Notum installer\nexec \"$(dirname \"$0\")/../share/notum/{name}/notum\" \"$@\"\n"
            ),
        )
    };
    fs::create_dir_all(&package).unwrap();
    fs::create_dir_all(launcher.parent().unwrap()).unwrap();
    fs::write(&launcher, script).unwrap();
    (package, launcher)
}

// Run against the actual release artifact in each native packaging job.
#[test]
#[ignore = "requires NOTUM_TEST_ARCHIVE from the native packaging step"]
fn native_archive() {
    let host = host().unwrap();
    let bytes = fs::read(env::var_os("NOTUM_TEST_ARCHIVE").unwrap()).unwrap();
    let (_guard, temp) = installation_fixture();
    let (root, launcher) = layout(temp.path(), host, "0.0.0");
    let mut inventory = String::new();
    for bin in ["notum", "notum-editor"] {
        let bin = format!("{bin}{}", env::consts::EXE_SUFFIX);
        fs::write(root.join(&bin), b"previous").unwrap();
        inventory.push_str(&format!("{}  {bin}\n", digest(b"previous")));
    }
    fs::write(root.join("SHA256SUMS"), inventory).unwrap();
    let v = env!("CARGO_PKG_VERSION");
    Signed::new(v, host, bytes)
        .run(
            &root.join(format!("notum{}", env::consts::EXE_SUFFIX)),
            host,
            "0.0.0",
            Action::Update(None),
        )
        .unwrap();
    assert!(
        fs::read_to_string(launcher)
            .unwrap()
            .contains(&format!("notum-{v}-{host}"))
    );
}

#[cfg(unix)]
mod unix {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::process::Command;

    fn package(version: &str, reported: &str) -> Signed {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::fast()));
        let mut add = |file: &str, data: &str| {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o755);
            header.set_cksum();
            tar.append_data(
                &mut header,
                format!("notum-{version}-{HOST}/{file}"),
                data.as_bytes(),
            )
            .unwrap();
        };
        let script = format!(
            "#!/bin/sh\ncase \"$1\" in --version) echo notum {reported};; fonts|validate) exit 0;; *) exit 1;; esac\n"
        );
        add("notum", &script);
        add("notum-editor", "editor");
        add(
            "SHA256SUMS",
            &format!(
                "{}  notum\n{}  notum-editor\n",
                digest(script.as_bytes()),
                digest(b"editor")
            ),
        );
        Signed::new(version, HOST, tar.into_inner().unwrap().finish().unwrap())
    }

    fn initial(root: &Path) -> (PathBuf, PathBuf) {
        let (dir, launcher) = layout(root, HOST, "1.0.0");
        archive::unpack(
            &package("1.0.0", "1.0.0").bytes,
            &dir,
            &format!("notum-1.0.0-{HOST}"),
            HOST,
        )
        .unwrap();
        (dir.join("notum"), launcher)
    }

    fn active(launcher: &Path, v: &str) {
        let output = Command::new(launcher).arg("--version").output().unwrap();
        assert!(output.status.success());
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            format!("notum {v}")
        );
    }

    #[test]
    fn upgrade_rollback_redo_and_prune_only_the_old_slot() {
        let (_guard, tmp) = installation_fixture();
        let (first, launcher) = initial(tmp.path());
        let second = first
            .parent()
            .unwrap()
            .with_file_name(format!("notum-1.1.0-{HOST}"))
            .join("notum");
        let signed = package("1.1.0", "1.1.0");
        signed
            .run(&first, HOST, "1.0.0", Action::Update(None))
            .unwrap();
        active(&launcher, "1.1.0");
        signed
            .run(&second, HOST, "1.1.0", Action::Rollback)
            .unwrap();
        active(&launcher, "1.0.0");
        signed.run(&first, HOST, "1.0.0", Action::Rollback).unwrap();
        active(&launcher, "1.1.0");
        package("1.2.0", "1.2.0")
            .run(&second, HOST, "1.1.0", Action::Update(None))
            .unwrap();
        active(&launcher, "1.2.0");
        assert!(!first.exists());
        assert!(second.exists());
    }

    #[test]
    fn damaged_active_package_can_still_recover_offline() {
        let (_guard, tmp) = installation_fixture();
        let (first, launcher) = initial(tmp.path());
        let signed = package("1.1.0", "1.1.0");
        signed
            .run(&first, HOST, "1.0.0", Action::Update(None))
            .unwrap();
        let second = first
            .parent()
            .unwrap()
            .with_file_name(format!("notum-1.1.0-{HOST}"));
        fs::remove_file(second.join("notum-editor")).unwrap();
        signed
            .run(&second.join("notum"), HOST, "1.1.0", Action::Rollback)
            .unwrap();
        active(&launcher, "1.0.0");
        assert!(signed.run(&first, HOST, "1.0.0", Action::Rollback).is_err());
        assert!(second.exists());
    }

    #[test]
    fn reject_damage_smoke_failure_wrong_pin_and_concurrent_changes() {
        let (_guard, tmp) = installation_fixture();
        let (first, launcher) = initial(tmp.path());
        let before = fs::read(&launcher).unwrap();
        let mut signed = package("1.1.0", "1.1.0");
        let update = |s: &Signed, v| s.run(&first, HOST, "1.0.0", Action::Update(v));
        let version = stable("1.0.0").unwrap();
        let lock = Installation::open(&first, &version, HOST).unwrap();
        assert!(
            update(&signed, None)
                .unwrap_err()
                .to_string()
                .contains("in progress")
        );
        drop(lock);
        assert!(update(&signed, Some("1.2.0")).is_err());
        assert!(
            update(&package("1.1.0", "1.2.0"), None)
                .unwrap_err()
                .to_string()
                .contains("CLI version")
        );
        signed.bytes[0] ^= 1;
        assert!(
            update(&signed, None)
                .unwrap_err()
                .to_string()
                .contains("SHA-256")
        );
        assert_eq!(fs::read(&launcher).unwrap(), before);
        fs::write(&launcher, "custom").unwrap();
        assert!(
            update(&signed, None)
                .unwrap_err()
                .to_string()
                .contains("official installer")
        );
        assert_eq!(fs::read(&launcher).unwrap(), b"custom");
    }

    #[test]
    fn only_exact_pins_allow_downgrades_and_modified_slots_survive_cleanup() {
        let (_guard, tmp) = installation_fixture();
        let (first, launcher) = initial(tmp.path());
        let old = package("0.9.0", "0.9.0");
        assert!(
            old.run(&first, HOST, "1.0.0", Action::Update(None))
                .is_err()
        );
        old.run(&first, HOST, "1.0.0", Action::Update(Some("0.9.0")))
            .unwrap();
        active(&launcher, "0.9.0");
        let previous = first
            .parent()
            .unwrap()
            .with_file_name(format!("notum-0.9.0-{HOST}"))
            .join("notum");
        fs::write(&first, "changed").unwrap();
        assert!(old.run(&previous, HOST, "0.9.0", Action::Rollback).is_err());
        active(&launcher, "0.9.0");
        package("1.1.0", "1.1.0")
            .run(&previous, HOST, "0.9.0", Action::Update(None))
            .unwrap();
        assert_eq!(fs::read(first).unwrap(), b"changed");
    }
}
