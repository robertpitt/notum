"""Sign only verified, stable desktop builds from this release's revision."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

from version import ROOT, numbers


KEY = ROOT / "crates/notum-update/release-key.hex"
HOSTS = (
    "aarch64-apple-darwin",
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
)


def manifest(dist, version, revision):
    numbers(version)
    if not re.fullmatch("[0-9a-f]{40}", revision):
        raise ValueError("Expected a release commit SHA")
    platforms = {}
    for host in HOSTS:
        base = f"notum-{version}-{host}"
        path = dist / (base + (".zip" if "windows" in host else ".tar.gz"))
        evidence = json.loads((dist / f"{base}.evidence.json").read_bytes())
        with path.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        size = path.stat().st_size
        if (evidence["host"] != host or evidence["version"] != version
                or evidence["revision"] != revision or evidence["dirty"] is not False
                or evidence["package_sha256"] != digest or not 0 < size <= 128 << 20):
            raise ValueError(f"Unverified desktop archive: {path.name}")
        platforms[host] = {"size": size, "sha256": digest}
    data = {"format": 1, "channel": "stable", "version": version, "platforms": platforms}
    return (json.dumps(data, sort_keys=True, indent=2) + "\n").encode()


def sign(dist, payload, private_key, public_hex):
    # No secret in command arguments, the output directory or child environments.
    der = subprocess.check_output(
        ["openssl", "pkey", "-pubout", "-outform", "DER"], input=private_key
    )
    # RFC 8410 Ed25519 SubjectPublicKeyInfo, followed by the 32-byte public key.
    if len(der) != 44 or der.hex() != "302a300506032b6570032100" + public_hex.strip():
        raise ValueError("Signing key does not match the Notum release key")
    path = dist / "update.json"
    path.write_bytes(payload)
    signature = subprocess.check_output(
        ["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", "/dev/stdin", "-in", path],
        input=private_key,
    )
    if len(signature) != 64:
        raise ValueError("Expected an Ed25519 signature")
    (dist / "update.json.sig").write_bytes(signature)


if __name__ == "__main__":
    dist = Path(sys.argv[1])
    key = os.environ.pop("NOTUM_UPDATE_SIGNING_KEY", "").encode()
    if not key:
        raise SystemExit("Missing NOTUM_UPDATE_SIGNING_KEY Actions secret")
    sign(dist, manifest(dist, sys.argv[2], os.environ["GITHUB_SHA"]), key, KEY.read_text())
