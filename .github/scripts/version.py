"""Prepare a Notum version locally or classify a push in GitHub Actions."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tomllib


ROOT = Path(__file__).resolve().parents[2]
CARGO = ROOT / "Cargo.toml"
ANDROID = ROOT / "apps/android/Cargo.toml"
GRADLE = ROOT / "apps/android/platform/android/app/build.gradle"
IOS_CONFIG = ROOT / "apps/ios/Notum.xcconfig"
IOS_BUILD = ROOT / "apps/ios/build.sh"
README = ROOT / "README.md"
DOWNLOADS = (
    "aarch64-apple-darwin.tar.gz",
    "x86_64-unknown-linux-gnu.tar.gz",
    "x86_64-pc-windows-msvc.zip",
    "x86_64-pc-windows-msvc.exe",
)


def numbers(version):
    if not re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version):
        raise ValueError(f"Expected a stable MAJOR.MINOR.PATCH version, got {version!r}")
    return tuple(map(int, version.split(".")))


def workspace_version(manifest):
    return tomllib.loads(manifest)["workspace"]["package"]["version"]


def check_downloads(readme, version):
    base = "https://github.com/robertpitt/notum/releases/latest/download/"
    links = re.findall(re.escape(base) + r"(notum-[^)\s]+)", readme)
    expected = [f"notum-{version}-{asset}" for asset in DOWNLOADS]
    if sorted(links) != sorted(expected):
        raise ValueError(f"Expected one README download link per desktop package for {version}")


def should_release(event_name, ref, event, version):
    if event_name != "push" or ref != "refs/heads/main":
        return False
    if event["created"] or event["deleted"] or event["forced"]:
        return False
    # A push can contain several commits. Compare the two tips of main.
    before = event["before"]
    if not re.fullmatch("[0-9a-f]{40}", before) or before == "0" * 40:
        raise ValueError("Missing the previous main revision")
    previous = subprocess.check_output(["git", "show", f"{before}:Cargo.toml"], cwd=ROOT, text=True)
    return numbers(version) > numbers(workspace_version(previous))


def plan():
    version = workspace_version(CARGO.read_text())
    numbers(version)
    publish = should_release(
        os.environ["GITHUB_EVENT_NAME"],
        os.environ["GITHUB_REF"],
        json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text()),
        version,
    )
    if publish and (
        tomllib.loads(ANDROID.read_text())["package"]["version"] != version
        or f"versionName '{version}'" not in GRADLE.read_text()
        or f"MARKETING_VERSION = {version}" not in IOS_CONFIG.read_text().splitlines()
        or f"${{MARKETING_VERSION:-{version}}}" not in IOS_BUILD.read_text()
    ):
        raise ValueError(
            "Mobile versions are out of sync. Use version.py bump before pushing."
        )
    if publish:
        check_downloads(README.read_text(), version)
    summary = f"Release v{version} after checks pass" if publish else f"Checks only for {version}"
    print(summary)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as report:
            print(f"### {summary}", file=report)
    with open(os.environ["GITHUB_OUTPUT"], "a") as output:
        print(f"version={version}", file=output)
        print(f"publish={str(publish).lower()}", file=output)


def bump(version):
    old = workspace_version(CARGO.read_text())
    if numbers(version) <= numbers(old):
        raise ValueError(f"The next version must be higher than {old}")

    paths = [
        CARGO,
        ANDROID,
        GRADLE,
        IOS_CONFIG,
        IOS_BUILD,
        README,
        CARGO.with_suffix(".lock"),
        ANDROID.with_suffix(".lock"),
    ]
    original = {path: path.read_text() for path in paths}
    check_downloads(original[README], old)
    changes = {}
    for path, pattern, count in (
        (CARGO, f'version = "{old}"', 1),
        (ANDROID, f'version = "{old}"', 1),
        (GRADLE, f"versionName '{old}'", 1),
        (IOS_CONFIG, f"MARKETING_VERSION = {old}", 1),
        (IOS_BUILD, f"${{MARKETING_VERSION:-{old}}}", 1),
        (README, f"/latest/download/notum-{old}-", len(DOWNLOADS)),
    ):
        if original[path].count(pattern) != count:
            raise ValueError(f"Check the version in {path.relative_to(ROOT)}")
        changes[path] = original[path].replace(pattern, pattern.replace(old, version))
    changes[GRADLE], matched = re.subn(
        r"(?m)^(\s*versionCode )([0-9]+)$",
        lambda match: match[1] + str(int(match[2]) + 1),
        changes[GRADLE],
    )
    if matched != 1:
        raise ValueError("Expected one Android versionCode")

    try:
        for path, contents in changes.items():
            path.write_text(contents)
        for manifest in (CARGO, ANDROID):
            subprocess.run(
                ["cargo", "update", "--workspace", "--offline", "--manifest-path", manifest],
                cwd=ROOT,
                check=True,
            )
    except (OSError, subprocess.CalledProcessError, KeyboardInterrupt):
        for path, contents in original.items():
            path.write_text(contents)
        raise


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(required=True, dest="command")
    commands.add_parser("plan", help="classify the GitHub event")
    commands.add_parser("bump", help="prepare a release locally").add_argument("version")
    args = parser.parse_args()
    try:
        if args.command == "bump":
            bump(args.version)
            print(f"Prepared {args.version}. Review and commit the updated files together.")
        else:
            plan()
    except ValueError as error:
        parser.error(str(error))
