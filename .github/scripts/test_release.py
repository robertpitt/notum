"""Check native archive layout and the checksums consumed by the publish job."""

import hashlib
from pathlib import Path
import tempfile
import unittest
import zipfile

from apps.cli.tools import release


class ReadmeTests(unittest.TestCase):
    def test_downloads_link_to_releases_without_pinning_a_version(self):
        readme = (release.ROOT / "README.md").read_text()
        releases = "https://github.com/robertpitt/notum/releases"
        self.assertIn(f'href="{releases}">Downloads</a>', readme)
        self.assertNotIn(f"{releases}/latest/download/notum-", readme)


class DesktopArchiveTests(unittest.TestCase):
    def setUp(self):
        build = release.ROOT / "build"
        build.mkdir(exist_ok=True)
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory(dir=build)))

    def test_windows_downloads_keep_the_two_cli_builds_distinct(self):
        name = "notum-0.1.0-x86_64-pc-windows-msvc"
        package = self.work / name
        (package / "fonts").mkdir(parents=True)
        files = {
            "notum.exe": b"shared fonts",
            "notum-editor.exe": b"desktop editor",
            "fonts/NotumHan-Regular.ttf": b"example face",
        }
        for path, data in files.items():
            (package / path).write_bytes(data)
        archive, unpacked = release.archive(package, release.WINDOWS)
        self.assertEqual(archive.name, name + ".zip")
        with zipfile.ZipFile(archive) as bundle:
            self.assertIsNone(bundle.testzip())
            self.assertEqual(
                set(bundle.namelist()), {f"{name}/{p}" for p in [*files, "SHA256SUMS"]}
            )
        manifest = (unpacked / "SHA256SUMS").read_bytes()
        for path, data in files.items():
            self.assertEqual((unpacked / path).read_bytes(), data)
            self.assertIn(f"{hashlib.sha256(data).hexdigest()}  {path}\n".encode(), manifest)

        dist = self.work / "dist"
        dist.mkdir()
        portable = self.work / "notum.exe"
        portable.write_bytes(b"embedded fonts")
        for source, suffix in [(archive, ".zip"), (portable, ".exe")]:
            dest = dist / (name + suffix)
            digest = release.save_artifact(source, dest)
            self.assertEqual(digest, hashlib.sha256(source.read_bytes()).hexdigest())
            self.assertEqual(dest.read_bytes(), source.read_bytes())
            self.assertEqual(
                (dist / (dest.name + ".sha256")).read_bytes(),
                f"{digest}  {dest.name}\n".encode(),
            )

    def test_unix_archive_keeps_executable_mode(self):
        host = "x86_64-unknown-linux-gnu"
        package = self.work / f"notum-0.1.0-{host}"
        package.mkdir()
        cli = package / "notum"
        cli.write_bytes(b"command")
        cli.chmod(0o755)
        archive, unpacked = release.archive(package, host)
        self.assertEqual(archive.name, package.name + ".tar.gz")
        self.assertEqual((unpacked / "notum").read_bytes(), cli.read_bytes())
        self.assertEqual((unpacked / "notum").stat().st_mode, cli.stat().st_mode)
