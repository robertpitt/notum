use crate::Result;
use ring::signature::{ED25519, UnparsedPublicKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub fn stable(text: &str) -> Result<Version> {
    let version = Version::parse(text).map_err(|_| "expected a stable version such as 1.2.3")?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err("only stable MAJOR.MINOR.PATCH versions are supported".into());
    }
    Ok(version)
}

pub fn public_key(hex: &str) -> Result<[u8; 32]> {
    let hex = hex.trim();
    if hex.len() != 64 || !hex.is_ascii() {
        return Err("invalid embedded release key".into());
    }
    let mut key = [0; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?;
    }
    Ok(key)
}

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    format: u32,
    channel: String,
    version: String,
    platforms: BTreeMap<String, Asset>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asset {
    pub size: u64,
    pub sha256: String,
}

pub struct Release {
    pub version: Version,
    pub asset: Asset,
}

pub fn verify(bytes: &[u8], signature: &[u8], key: &[u8; 32], host: &str) -> Result<Release> {
    UnparsedPublicKey::new(&ED25519, key)
        .verify(bytes, signature)
        .map_err(|_| "invalid Notum update signature")?;
    let mut manifest: Manifest = serde_json::from_slice(bytes)?;
    if manifest.format != 1 || manifest.channel != "stable" {
        return Err("unsupported Notum update format or channel".into());
    }
    let version = stable(&manifest.version)?;
    let asset = manifest
        .platforms
        .remove(host)
        .ok_or_else(|| format!("no signed release for {host}"))?;
    if !(1..=128 << 20).contains(&asset.size)
        || asset.sha256.len() != 64
        || !asset.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("invalid signed archive size or digest".into());
    }
    Ok(Release { version, asset })
}
