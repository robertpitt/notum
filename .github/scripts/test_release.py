"""Check native archive layout and the checksums consumed by the publish job."""

import hashlib
from pathlib import Path
import tempfile
import unittest
import zipfile

import check_desktop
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
        for host, machine in (
            ("x86_64-pc-windows-msvc", 0x8664),
            ("aarch64-pc-windows-msvc", 0xAA64),
        ):
            with self.subTest(host=host):
                self.check_windows_downloads(host, machine)

    def test_skill_is_portable_after_extraction(self):
        for host in ("x86_64-pc-windows-msvc", "aarch64-apple-darwin"):
            with self.subTest(host=host):
                package = self.work / f"notum-0.1.0-{host}"
                release.stage_skill(package)
                _, unpacked = release.archive(package, host)
                skill = unpacked / "skills/notum"
                for name in ("SKILL.md", "agents/openai.yaml", "assets/brief.notum"):
                    self.assertEqual(
                        (skill / name).read_bytes(), (release.SKILL / name).read_bytes()
                    )

    def test_standalone_skill_is_reproducible(self):
        dist = self.work / "dist"
        digest = release.skill_archive(dist)
        self.assertEqual(release.skill_archive(dist), digest)
        archive = dist / "notum-skill.zip"
        self.assertEqual((dist / "notum-skill.zip.sha256").read_text(), f"{digest}  {archive.name}\n")
        with zipfile.ZipFile(archive) as bundle:
            self.assertEqual(bundle.namelist(), [f"notum/{name}" for name in release.SKILL_FILES])
            for name in release.SKILL_FILES:
                self.assertEqual(bundle.read(f"notum/{name}"), (release.SKILL / name).read_bytes())

    def check_windows_downloads(self, host, machine):
        name = f"notum-0.1.0-{host}"
        header = b"MZ" + bytes(58) + b"\x40\0\0\0PE\0\0" + machine.to_bytes(2, "little")
        package = self.work / name
        (package / "fonts").mkdir(parents=True)
        files = {
            "notum.exe": header + b"shared fonts",
            "notum-editor.exe": header + b"desktop editor",
            "fonts/NotumHan-Regular.ttf": b"example face",
        }
        for path, data in files.items():
            (package / path).write_bytes(data)
        archive, unpacked = release.archive(package, host)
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
        dist.mkdir(exist_ok=True)
        portable = self.work / "notum.exe"
        portable.write_bytes(header + b"embedded fonts")
        for source, suffix in [(archive, ".zip"), (portable, ".exe")]:
            dest = dist / (name + suffix)
            digest = release.save_artifact(source, dest)
            self.assertEqual(digest, hashlib.sha256(source.read_bytes()).hexdigest())
            self.assertEqual(dest.read_bytes(), source.read_bytes())
            self.assertEqual(
                (dist / (dest.name + ".sha256")).read_bytes(),
                f"{digest}  {dest.name}\n".encode(),
            )
        check_desktop.check(dist, host, "0.1.0")
        other = 0x8664 if machine == 0xAA64 else 0xAA64
        (dist / f"{name}.exe").write_bytes(header[:-2] + other.to_bytes(2, "little"))
        with self.assertRaisesRegex(ValueError, name):
            check_desktop.check(dist, host, "0.1.0")

    def test_unix_archive_keeps_executable_mode(self):
        elf = b"\x7fELF\x02\x01" + bytes(12)
        for host, header in (
            ("x86_64-unknown-linux-gnu", elf + b"\x3e\0"),
            ("aarch64-unknown-linux-gnu", elf + b"\xb7\0"),
            ("aarch64-apple-darwin", b"\xcf\xfa\xed\xfe\x0c\0\0\x01"),
        ):
            with self.subTest(host=host):
                self.check_unix_archive(host, header)

    def check_unix_archive(self, host, header):
        package = self.work / f"notum-0.1.0-{host}"
        package.mkdir()
        cli = package / "notum"
        cli.write_bytes(header + b"command")
        cli.chmod(0o755)
        editor = package / "notum-editor"
        editor.write_bytes(header + b"editor")
        if host.endswith("apple-darwin"):
            app = package / "Notum.app/Contents/MacOS/notum-editor"
            app.parent.mkdir(parents=True)
            app.write_bytes(editor.read_bytes())
        archive, unpacked = release.archive(package, host)
        self.assertEqual(archive.name, package.name + ".tar.gz")
        self.assertEqual((unpacked / "notum").read_bytes(), cli.read_bytes())
        self.assertEqual((unpacked / "notum").stat().st_mode, cli.stat().st_mode)
        check_desktop.check(self.work, host, "0.1.0")
        editor.write_bytes(header[:-1])
        (package / "SHA256SUMS").unlink()
        release.archive(package, host)
        with self.assertRaisesRegex(ValueError, "notum-editor"):
            check_desktop.check(self.work, host, "0.1.0")
