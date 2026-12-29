"""Check the extracted desktop packages without touching account registrations."""

import os
from pathlib import Path
import plistlib
import shutil
import struct
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

from apps.cli.tools import release


class DesktopPackages(unittest.TestCase):
    def setUp(self):
        build = release.ROOT / "build"
        build.mkdir(exist_ok=True)
        self.work = Path(self.enterContext(tempfile.TemporaryDirectory(dir=build)))

    def staged(self, host):
        package = self.work / f"notum-1.2.3-{host}"
        package.mkdir()
        (package / "notices").mkdir()
        (package / "notices/NOTICE.txt").write_text("Licences")
        if host.endswith("-apple-darwin"):
            (self.work / "notum-editor").write_bytes(b"embedded fonts")
        else:
            name = "notum-editor.exe" if "windows" in host else "notum-editor"
            (package / name).write_bytes(b"shared fonts")
            (package / name).chmod(0o755)
        release.stage_desktop(package, host, "1.2.3", self.work)
        archive, unpacked = release.archive(package, host)
        self.assertTrue((unpacked / "INSTALL.md").is_file())
        return archive, unpacked

    @unittest.skipIf(os.name == "nt", "macOS archives contain a Unix symlink")
    def test_mac_app_can_leave_the_archive(self):
        _, package = self.staged("aarch64-apple-darwin")
        app = package / "Notum.app"
        info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
        self.assertEqual(info["CFBundleShortVersionString"], "1.2.3")
        self.assertEqual(info["CFBundleVersion"], "1.2.3")
        self.assertEqual((package / "notum-editor").resolve(),
                         app / "Contents/MacOS" / info["CFBundleExecutable"])
        copied = shutil.copytree(app, self.work / "Applications/Notum.app") / "Contents"
        self.assertEqual((copied / "MacOS/notum-editor").read_bytes(), b"embedded fonts")
        self.assertTrue((copied / "Resources/notices/NOTICE.txt").is_file())
        doc, = info["CFBundleDocumentTypes"]
        exported, = info["UTExportedTypeDeclarations"]
        self.assertEqual(doc["CFBundleTypeRole"], "Editor")
        self.assertEqual(doc["LSItemContentTypes"], [exported["UTTypeIdentifier"]])
        self.assertEqual(exported["UTTypeIdentifier"], "dev.notum.manuscript")
        self.assertEqual(exported["UTTypeTagSpecification"]["public.filename-extension"], ["notum"])
        self.assertEqual(doc["CFBundleTypeIconFile"], exported["UTTypeIconFile"])
        for key in (doc["CFBundleTypeIconFile"], info["CFBundleIconFile"]):
            icon = (copied / "Resources" / key).read_bytes()
            self.assertEqual(struct.unpack(">4sI", icon[:8]), (b"icns", len(icon)))

    def test_windows_launches_one_quoted_path_with_a_document_icon(self):
        for arch in ("x86_64", "aarch64"):
            with self.subTest(arch=arch):
                archive, package = self.staged(f"{arch}-pc-windows-msvc")
                self.assertEqual(archive.suffix, ".zip")
                script = package / "Register-Notum.ps1"
                source = script.read_text()
                self.assertIn('"{0}" -- "%1"', source)
                self.assertIn("OpenWithProgids", source)
                self.assertIn("FileAssociations", source)
                self.assertIn("DefaultIcon", source)
                self.assertNotIn("UserChoice", source)
                for name in ("notum.ico", "text-x-notum.ico"):
                    self.assertIn(name, source)
                    data = (package / "desktop" / name).read_bytes()
                    self.assertEqual(struct.unpack("<HHH", data[:6]), (0, 1, 7))
                # Parse, never invoke, the downloaded script on Windows runners.
                if os.name == "nt":
                    subprocess.run([
                        "powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
                        "$ErrorActionPreference='Stop'; [void][scriptblock]::Create("
                        "(Get-Content -LiteralPath ./Register-Notum.ps1 -Raw))",
                    ], cwd=package, check=True)

    @unittest.skipIf(os.name == "nt", "requires POSIX utilities")
    def test_linux_register_and_remove_in_isolated_data_home(self):
        archive, package = self.staged("aarch64-unknown-linux-gnu")
        self.assertTrue(archive.name.endswith(".tar.gz"))
        package = package.rename(self.work / 'Print "proof" $new 75%')
        data = self.work / "user data"
        tools = self.work / "bin"
        tools.mkdir()
        for tool in ("update-mime-database", "update-desktop-database"):
            if not shutil.which(tool):
                stub = tools / tool
                stub.write_text('#!/bin/sh\ntest -d "$1"\n')
                stub.chmod(0o755)
        env = dict(os.environ, HOME=str(self.work), XDG_DATA_HOME=str(data),
                   PATH=str(tools) + os.pathsep + os.environ["PATH"])
        installer = package / "install-desktop.sh"
        subprocess.run([installer], env=env, cwd=self.work, check=True)
        desktop = data / "applications/dev.notum.editor.desktop"
        mime = data / "mime/packages/dev.notum.editor.xml"
        app = data / "icons/hicolor/scalable/apps/dev.notum.editor.svg"
        file = data / "icons/hicolor/scalable/mimetypes/text-x-notum.svg"
        self.assertIn('MimeType=text/x-notum;', desktop.read_text())
        self.assertIn(r'Print \\"proof\\" \\$new 75%%/notum-editor" -- %F', desktop.read_text())
        self.assertEqual(ET.parse(mime).find(".//{*}glob").attrib["pattern"], "*.notum")
        for path in (app, file):
            self.assertTrue(ET.parse(path).getroot().tag.endswith("}svg"))
        if shutil.which("desktop-file-validate"):
            subprocess.run(["desktop-file-validate", desktop], check=True)
        subprocess.run([installer, "--uninstall"], env=env, cwd=self.work, check=True)
        for path in (desktop, mime, app, file):
            self.assertFalse(path.exists())
