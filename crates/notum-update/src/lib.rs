//! Signed updates for the Notum desktop installers. Only an explicit update
//! may connect to the network. Rollback uses the last local installation.

mod archive;
mod install;
mod manifest;
#[cfg(test)]
mod tests;

use install::Installation;
use manifest::{Asset, Release, stable};
use semver::Version;
use std::{env, path::Path, sync::Arc, time::Duration};

/// Failures leave the active launcher unchanged.
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// The caller chooses the operation. A pin is the only online downgrade path.
#[derive(Clone, Copy, Debug)]
pub enum Action<'a> {
    /// Verify the latest manifest without writing to the installation.
    Check,
    /// Activate the latest stable build, or exactly the specified stable version.
    Update(Option<&'a str>),
    /// Swap the current and previous versions without a network request.
    Rollback,
}

const REPO: &str = "https://github.com/robertpitt/notum/releases";
const KEY: &str = include_str!("../release-key.hex");

fn host() -> Result<&'static str> {
    match (env::consts::OS, env::consts::ARCH) {
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("linux", "x86_64") if cfg!(target_env = "gnu") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") if cfg!(target_env = "gnu") => Ok("aarch64-unknown-linux-gnu"),
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        _ => Err("no Notum desktop releases for this platform".into()),
    }
}

fn name(version: &Version, host: &str) -> String {
    format!("notum-{version}-{host}")
}

fn fetch(url: &str, limit: u64) -> Result<Vec<u8>> {
    // Share the workspace ring provider with signature verification.
    #[expect(
        deprecated,
        reason = "use the existing rustls ring backend on every desktop target"
    )]
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(5)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .new_agent();
    let mut response = agent.get(url).call().map_err(|err| match err {
        ureq::Error::StatusCode(404)
            if url.ends_with("update.json") || url.ends_with("update.json.sig") =>
        {
            format!("no signed update manifest available at {url}. The installation is unchanged.")
        }
        _ => format!("cannot download {url}: {err}"),
    })?;
    Ok(response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()?)
}

/// Run an explicit maintenance command for this executable. Mutating operations
/// require an active installer-managed launcher. Returns a status for the UI.
pub fn run(action: Action<'_>) -> Result<String> {
    let pin = manifest::public_key(KEY)?;
    execute(
        action,
        &env::current_exe()?,
        stable(env!("CARGO_PKG_VERSION"))?,
        host()?,
        &pin,
        fetch,
    )
}

fn execute(
    action: Action<'_>,
    exe: &Path,
    current: Version,
    host: &str,
    key: &[u8; 32],
    mut get: impl FnMut(&str, u64) -> Result<Vec<u8>>,
) -> Result<String> {
    let wanted = match action {
        Action::Update(Some(v)) => Some(stable(v)?),
        _ => None,
    };
    let install = if matches!(action, Action::Check) {
        None
    } else {
        Some(Installation::open(exe, &current, host)?)
    };
    if matches!(action, Action::Rollback) {
        let managed = install.ok_or("rollback requires a managed installation")?;
        let version = managed.rollback()?;
        return Ok(format!("Rolled back Notum {current} to {version}."));
    }

    let base = match &wanted {
        Some(v) => format!("{REPO}/download/v{v}"),
        None => format!("{REPO}/latest/download"),
    };
    let payload = get(&format!("{base}/update.json"), 64 * 1024)?;
    let signature = get(&format!("{base}/update.json.sig"), 64)?;
    let Release { version, asset } = manifest::verify(&payload, &signature, key, host)?;
    if let Some(pin) = &wanted
        && *pin != version
    {
        return Err(
            format!("signed version {version} does not match requested version {pin}").into(),
        );
    }
    if version == current {
        return Ok(format!("Notum {current} is already installed."));
    }
    if wanted.is_none() && version < current {
        return Err(format!(
            "refusing to downgrade Notum {current} to {version} without an explicit version"
        )
        .into());
    }
    let Some(install) = install else {
        return Ok(format!(
            "Notum {current} installed. Version {version} available. Run 'notum update'."
        ));
    };
    let Asset { size, sha256 } = asset;
    let filename = name(&version, host);
    let suffix = if host.ends_with("windows-msvc") {
        "zip"
    } else {
        "tar.gz"
    };
    // Never use a remote URL from the manifest or a moving Latest link for the archive.
    let bytes = get(
        &format!("{REPO}/download/v{version}/{filename}.{suffix}"),
        size,
    )?;
    if bytes.len() as u64 != size || manifest::digest(&bytes) != sha256 {
        return Err("download size or SHA-256 does not match the signed manifest".into());
    }
    install.activate(&version, &bytes)?;
    Ok(format!(
        "Updated Notum {current} to {version}. Run 'notum rollback' to undo."
    ))
}
