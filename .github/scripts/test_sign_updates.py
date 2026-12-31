"""Exercise the release signer with ephemeral keys and five tiny archives."""

import hashlib
import json
import subprocess
import tempfile
import unittest
from pathlib import Path

import sign_updates as signer


class SigningTests(unittest.TestCase):
    def setUp(self):
        build = signer.ROOT / "build"
        build.mkdir(exist_ok=True)
        self.dist = Path(self.enterContext(tempfile.TemporaryDirectory(dir=build)))
        self.sha = "1" * 40
        for host in signer.HOSTS:
            base = f"notum-1.2.3-{host}"
            data = host.encode()
            path = self.dist / (base + (".zip" if "windows" in host else ".tar.gz"))
            path.write_bytes(data)
            record = dict(version="1.2.3", host=host, dirty=False, revision=self.sha,
                          package_sha256=hashlib.sha256(data).hexdigest())
            (self.dist / f"{base}.evidence.json").write_text(json.dumps(record))

    def test_verify_exact_bytes_reject_wrong_key_and_reproduce(self):
        private = subprocess.check_output(["openssl", "genpkey", "-algorithm", "ED25519"])
        public = subprocess.check_output(
            ["openssl", "pkey", "-pubout", "-outform", "DER"], input=private
        )
        payload = signer.manifest(self.dist, "1.2.3", self.sha)
        self.assertEqual(set(json.loads(payload)["platforms"]), set(signer.HOSTS))
        with self.assertRaises(ValueError):
            signer.sign(self.dist, payload, private, "00" * 32)
        self.assertFalse((self.dist / "update.json").exists())
        signer.sign(self.dist, payload, private, public[-32:].hex())
        signature = (self.dist / "update.json.sig").read_bytes()
        signer.sign(self.dist, payload, private, public[-32:].hex())
        self.assertEqual((self.dist / "update.json.sig").read_bytes(), signature)
        (self.dist / "key.der").write_bytes(public)
        subprocess.run(["openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-keyform", "DER",
                        "-inkey", "key.der", "-in", "update.json", "-sigfile", "update.json.sig"],
                       cwd=self.dist, check=True, capture_output=True)

    def test_wrong_revision_or_damaged_archive_fails(self):
        with self.assertRaises(ValueError):
            signer.manifest(self.dist, "1.2.3", "2" * 40)
        next(self.dist.glob("*.zip")).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            signer.manifest(self.dist, "1.2.3", self.sha)
