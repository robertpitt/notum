"""Run the piped installer against local release archives in an isolated home."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[2]


@unittest.skipIf(os.name == "nt", "Windows exercises install.ps1 with the native release ZIP")
class InstallerTests(unittest.TestCase):
    def setUp(self):
        (ROOT / "build").mkdir(exist_ok=True)
        self.home = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="test home ", dir=ROOT / "build")))
        self.bin = self.home / ".local/bin"
        self.launcher = self.bin / "notum"
        self.env = dict(HOME=str(self.home), SHELL="/bin/zsh", PATH=f"{self.home}:/usr/bin:/bin")
        self.command("uname", 'case "$1" in -s) echo "$OS";; -m) echo "$CPU";; esac')
        self.command("getconf", "exit 0")
        self.command("sysctl", "echo 0")
        self.command("curl", r'''
for arg do
    if [ "${last:-}" = -o ]; then output=$arg; fi
    last=$arg
done
base=https://github.com/robertpitt/notum/releases
case "$last" in
    "$base/latest") printf '%s/tag/v%s' "$base" "$VERSION" ;;
    "$base/download/v$VERSION/"*) cp "$HOME/${last##*/}" "$output" ;;
    *) exit 2 ;;
esac''')

    def command(self, name, body):
        file = self.home / name
        file.write_text("#!/bin/sh\nset -eu\n" + body + "\n")
        file.chmod(0o755)

    def release(self, version, target="x86_64-unknown-linux-gnu"):
        root = self.home / f"notum-{version}-{target}"
        root.mkdir()
        binary = root / "notum"
        binary.write_text(f"""#!/bin/sh
case "$1" in
    --version) echo 'notum {version}' ;;
    fonts) test -f "$(dirname "$0")/font" ;;
    *) printf '%s\\n' "$@" ;;
esac
""")
        binary.chmod(0o755)
        shutil.copy(binary, root / "notum-editor")
        (root / "font").touch()
        archive = self.home / (root.name + ".tar.gz")
        with tarfile.open(archive, "w:gz") as bundle:
            bundle.add(root, arcname=root.name)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        (self.home / (archive.name + ".sha256")).write_text(f"{digest}  {archive.name}\n")
        return archive

    def install(self, version, os_name="Linux", arch="x86_64", success=True, **opts):
        result = subprocess.run(
            ["sh"], cwd=self.home, input=(ROOT / "install.sh").read_text(),
            env=dict(self.env, VERSION=version, OS=os_name, CPU=arch, **opts),
            capture_output=True, text=True,
        )
        self.assertEqual(result.returncode == 0, success, result.stderr)
        return result.stderr

    def test_repeat_upgrade_and_failed_upgrade(self):
        self.release("1.0.0")
        self.install("1.0.0")
        self.install("1.0.0")
        self.assertEqual((self.home / ".zshrc").read_text().count("export PATH="), 1)
        self.assertEqual(subprocess.check_output([self.launcher, "two words", "*"]), b"two words\n*\n")
        self.release("1.0.1")
        self.install("1.0.1")
        self.release("1.0.2").write_bytes(b"corrupt")
        self.assertIn("SHA-256 mismatch", self.install("1.0.2", success=False))
        self.install("1.0.3", success=False)  # missing download
        self.assertEqual(subprocess.check_output([self.launcher, "--version"]), b"notum 1.0.1\n")
        self.assertFalse(list(self.home.glob(".local/share/notum/.install.*")))

    def test_skill_installs_only_into_a_new_prefix_and_rediscovers_it(self):
        helper = ROOT / ".agents/skills/notum/scripts/notum.py"
        prefix = self.home / "local tools"
        env = dict(self.env, OS="Linux", CPU="x86_64", VERSION="0.1.11")
        self.release(env["VERSION"])
        setup = [sys.executable, helper, "setup"]
        install = [*setup, "--install", prefix]
        installed = json.loads(subprocess.check_output(install, env=env))
        self.assertEqual(installed["cli"], str(prefix / "bin/notum"))
        self.assertFalse((self.home / ".zshrc").exists())
        env["NOTUM_PREFIX"] = str(prefix)
        self.assertEqual(json.loads(subprocess.check_output(setup, env=env)), installed)
        self.assertNotEqual(subprocess.run(install, env=env, capture_output=True).returncode, 0)
        env["VERSION"] = "0.1.10"
        self.release(env["VERSION"])
        result = subprocess.run([*setup, "--install", self.home / "older"], env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("0.1.11", json.loads(result.stdout)["error"])

    def test_arm_archives_and_custom_prefix(self):
        for os_name, cpu, host in [
            ("Linux", "aarch64", "aarch64-unknown-linux-gnu"),
            ("Darwin", "arm64", "aarch64-apple-darwin"),
        ]:
            prefix = self.home / os_name
            self.release("1.2.3", host)
            self.install("1.2.3", os_name, cpu, NOTUM_PREFIX=str(prefix))
            self.assertEqual(subprocess.check_output([prefix / "bin/notum", "--version"]), b"notum 1.2.3\n")
        self.assertFalse((self.home / ".zshrc").exists())

    def test_unsupported_platform_and_unmanaged_command(self):
        self.assertIn("No desktop build", self.install("1.0.0", "Darwin", "x86_64", success=False))
        self.assertIn("Invalid release tag", self.install("1.0.0-rc1", success=False))
        self.bin.mkdir(parents=True)
        self.launcher.write_text("mine")
        self.assertIn("Refusing to replace", self.install("1.0.0", success=False))
        self.assertEqual(self.launcher.read_text(), "mine")

    def test_signed_update_failure_never_falls_back_to_bootstrap(self):
        self.bin.mkdir(parents=True)
        self.command(".local/bin/notum", """# Managed by the Notum installer
case "$1" in
    --help) echo '  update      Check for a release' ;;
    update) echo 'signature rejected' >&2; exit 1 ;;
esac""")
        self.release("1.2.3")
        self.assertIn("signature rejected", self.install("1.2.3", success=False))
        self.assertFalse((self.home / ".local/share/notum").exists())
