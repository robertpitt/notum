from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import version


MAIN = "refs/heads/main"
PUSH = dict(created=False, deleted=False, forced=False, before="a" * 40)


class ReleasePlanTests(unittest.TestCase):
    def test_compare_push_tips_numerically(self):
        with patch(
            "subprocess.check_output", return_value='[workspace.package]\nversion="0.1.9"'
        ) as show:
            self.assertTrue(version.should_release("push", MAIN, PUSH, "0.1.10"))
            show.assert_called_once_with(
                ["git", "show", "a" * 40 + ":Cargo.toml"], cwd=version.ROOT, text=True
            )
            self.assertFalse(version.should_release("push", MAIN, PUSH, "0.1.9"))
            self.assertFalse(version.should_release("push", MAIN, PUSH, "0.1.8"))
            self.assertTrue(version.should_release("push", MAIN, PUSH, "0.2.0"))
            self.assertTrue(version.should_release("push", MAIN, PUSH, "1.0.0"))

    def test_only_normal_main_pushes(self):
        for event, ref, payload in [
            ("pull_request", MAIN, {}),
            ("release", MAIN, {}),
            ("push", "refs/tags/v1.0.0", PUSH),
            ("push", "refs/heads/topic", PUSH),
            ("push", MAIN, dict(PUSH, created=True)),
            ("push", MAIN, dict(PUSH, deleted=True)),
            ("push", MAIN, dict(PUSH, forced=True)),
        ]:
            with self.subTest(event=event, ref=ref, payload=payload):
                self.assertFalse(version.should_release(event, ref, payload, "1.0.0"))

    def test_missing_history_cannot_trigger_a_release(self):
        with self.assertRaises(ValueError):
            version.should_release("push", MAIN, dict(PUSH, before="0" * 40), "1.0.0")
        with patch("subprocess.check_output", side_effect=subprocess.CalledProcessError(1, "git")):
            with self.assertRaises(subprocess.CalledProcessError):
                version.should_release("push", MAIN, PUSH, "1.0.0")

    def test_only_stable_versions(self):
        for value in ("v0.1.1", "0.1", "01.0.1", "0.1.1-rc1", "0.1.1+build.2", "0.1.1\n"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                version.numbers(value)

    def test_read_workspace_version_not_dependency_version(self):
        manifest = '[workspace.package]\nversion="0.1.0"\n[dependencies.abc]\nversion="2.0.0"'
        self.assertEqual(version.workspace_version(manifest), "0.1.0")


class BumpTests(unittest.TestCase):
    def setUp(self):
        build = version.ROOT / "build"
        build.mkdir(exist_ok=True)
        root = Path(self.enterContext(tempfile.TemporaryDirectory(dir=build)))
        paths = {
            key: root / getattr(version, key).relative_to(version.ROOT)
            for key in ("CARGO", "ANDROID", "GRADLE", "IOS_CONFIG", "IOS_BUILD", "README")
        }
        self.enterContext(patch.multiple(version, ROOT=root, **paths))
        self.files = {
            version.CARGO: '[workspace.package]\nversion = "0.1.0"\n',
            version.ANDROID: '[package]\nversion = "0.1.0"\n',
            version.GRADLE: "    versionCode 8\n    versionName '0.1.0'\n",
            version.IOS_CONFIG: "MARKETING_VERSION = 0.1.0\n",
            version.IOS_BUILD: 'MARKETING_VERSION="${MARKETING_VERSION:-0.1.0}"\n',
            version.README: "\n".join(
                f"[Download](https://github.com/robertpitt/notum/releases/latest/download/notum-0.1.0-{asset})"
                for asset in version.DOWNLOADS
            ),
            version.CARGO.with_suffix(".lock"): "desktop",
            version.ANDROID.with_suffix(".lock"): "android",
        }
        for path, contents in self.files.items():
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(contents)

    def test_bump_updates_all_consumers(self):
        with patch("subprocess.run") as cargo:
            version.bump("0.1.1")
            self.assertEqual(
                [call.args[0][-1] for call in cargo.call_args_list],
                [version.CARGO, version.ANDROID],
            )
        for file in self.files:
            if file.suffix == ".lock":
                continue
            self.assertIn("0.1.1", file.read_text())
            self.assertNotIn("0.1.0", file.read_text())
        self.assertIn("versionCode 9", version.GRADLE.read_text())
        version.check_downloads(version.README.read_text(), "0.1.1")
        with self.assertRaises(ValueError):
            version.bump("0.1.1")

    def test_bump_rejects_missing_stale_or_duplicate_windows_downloads(self):
        original = self.files[version.README]
        exe = "notum-0.1.0-x86_64-pc-windows-msvc.exe"
        self.assertIn(exe, original)
        for replacement in ("", exe.replace("0.1.0", "0.0.9"), exe.replace(".exe", ".zip")):
            with self.subTest(replacement=replacement):
                version.README.write_text(original.replace(exe, replacement))
                with self.assertRaisesRegex(ValueError, "README download"):
                    version.bump("0.1.1")
                self.assertEqual(version.CARGO.read_text(), self.files[version.CARGO])

    def test_second_lockfile_failure_reverts_all_edits(self):
        def update(command, **kwargs):
            command[-1].with_suffix(".lock").write_text("changed")
            if command[-1] == version.ANDROID:
                raise subprocess.CalledProcessError(1, command)

        with (
            patch("subprocess.run", side_effect=update),
            self.assertRaises(subprocess.CalledProcessError),
        ):
            version.bump("0.1.1")
        for path, contents in self.files.items():
            self.assertEqual(path.read_text(), contents)
