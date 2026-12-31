"""Build offline packages, the standalone agent skill or the GitHub Pages site."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

ROOT = Path(__file__).resolve().parents[3]
DESKTOP = ROOT / "apps/editor/packaging"
SKILL = ROOT / ".agents/skills/notum"
SKILL_FILES = (
    "SKILL.md",
    "agents/openai.yaml",
    "assets/article.notum",
    "assets/book.notum",
    "assets/brief.notum",
    "assets/letter.notum",
    "assets/report.notum",
    "assets/slides.notum",
    "references/grammar.md",
    "references/schema.md",
    "references/syntax.md",
    "references/themes.md",
    "references/workflow.md",
    "scripts/install.ps1",
    "scripts/install.sh",
    "scripts/notum.py",
)


def stage_skill(package):
    # Only ship the reviewed files, even if local agent state is present.
    for name in SKILL_FILES:
        target = package / "skills/notum" / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(SKILL / name, target)


def is_windows(host):
    return host.endswith("-pc-windows-msvc")


def stage_desktop(package, host, version, release):
    """Ship opt-in desktop integration without changing the build machine."""
    shutil.copy(DESKTOP / "INSTALL.md", package)
    icons = DESKTOP / "icons"
    if host.endswith("-apple-darwin"):
        contents = package / "Notum.app/Contents"
        resources = contents / "Resources"
        resources.mkdir(parents=True)
        with (ROOT / "apps/editor/macos/Info.plist").open("rb") as source:
            info = plistlib.load(source)
        info.update(CFBundleVersion=version, CFBundleShortVersionString=version)
        with (contents / "Info.plist").open("wb") as dest:
            plistlib.dump(info, dest)
        for name in ("notum.icns", "text-x-notum.icns"):
            shutil.copy(icons / name, resources)
        shutil.copytree(package / "notices", resources / "notices")
        # The app can move to Applications on its own. Use the restored
        # embedded-font build and keep the CLI's sibling entry point.
        executable = contents / "MacOS" / info["CFBundleExecutable"]
        executable.parent.mkdir()
        shutil.copy(release / "notum-editor", executable)
        (package / "notum-editor").symlink_to(executable.relative_to(package))
    elif is_windows(host) or "-linux-" in host:
        assets = package / "desktop"
        assets.mkdir()
        if is_windows(host):
            shutil.copy(DESKTOP / "Register-Notum.ps1", package)
            extension = "ico"
        else:
            shutil.copy(DESKTOP / "install-desktop.sh", package)
            shutil.copy(DESKTOP / "notum.xml", assets)
            extension = "svg"
        for name in ("notum", "text-x-notum"):
            shutil.copy(icons / f"{name}.{extension}", assets)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def save_artifact(source, destination):
    shutil.copy(source, destination)
    digest = checksum(destination)
    # The Linux publish job compares the complete sha256sum line byte for byte.
    destination.with_name(destination.name + ".sha256").write_text(
        f"{digest}  {destination.name}\n", encoding="utf-8", newline="\n"
    )
    return digest


def skill_archive(dist):
    dist.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dist.parent) as tmp:
        candidate = Path(tmp) / "notum-skill.zip"
        with zipfile.ZipFile(candidate, "w") as bundle:
            for name in SKILL_FILES:
                # A fixed timestamp and mode keep reruns of a draft release identical.
                entry = zipfile.ZipInfo(f"notum/{name}")
                entry.create_system = 3
                entry.external_attr = 0o100644 << 16
                bundle.writestr(entry, (SKILL / name).read_bytes())
        return save_artifact(candidate, dist / candidate.name)


def archive(package, host):
    """Pack the directory, then verify the files from the actual download."""
    paths = sorted(f for f in package.rglob("*") if f.is_file())
    (package / "SHA256SUMS").write_text(
        "".join(f"{checksum(f)}  {f.relative_to(package).as_posix()}\n" for f in paths),
        encoding="utf-8",
        newline="\n",
    )
    extracted = package.parent / "verify"
    if is_windows(host):
        candidate = package.parent / (package.name + ".zip")
        with zipfile.ZipFile(candidate, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
            for path in [*paths, package / "SHA256SUMS"]:
                bundle.write(path, path.relative_to(package.parent).as_posix())
        with zipfile.ZipFile(candidate) as bundle:
            bundle.extractall(extracted)
    else:
        candidate = package.parent / (package.name + ".tar.gz")
        with tarfile.open(candidate, "w:gz") as bundle:
            bundle.add(package, arcname=package.name)
        with tarfile.open(candidate) as bundle:
            bundle.extractall(extracted, filter="data")
    unpacked = extracted / package.name
    for row in (unpacked / "SHA256SUMS").read_text(encoding="utf-8").splitlines():
        expected, path = row.split("  ", 1)
        if checksum(unpacked / path) != expected:
            raise RuntimeError(f"checksum mismatch for {path}")
    return candidate, unpacked


def notices(meta, dest, *, target=None):
    # Copy notices and license texts from the exact crates used in this build.
    packages = set()
    names = ("notum-editor",) if target else ("notum-cli", "notum-editor")
    for name in names:
        tree = output(
            "cargo", "tree", "--offline", "--locked", "--prefix", "none",
            "--format", "{p}", "-p", name, "-e", "normal",
            *(["--target", target] if target else []),
        )
        packages.update(tuple(row.split()[:2]) for row in tree.splitlines())
    index = []
    for package in meta["packages"]:
        name, version = package["name"], package["version"]
        if not package["source"] or (name, "v" + version) not in packages:
            continue
        src = Path(package["manifest_path"]).parent
        folder = dest / f"{name}-{version}"
        folder.mkdir()
        for path in src.iterdir():
            if path.is_file() and path.name.lower().startswith(
                ("license", "licence", "copying", "notice", "unlicense")
            ):
                shutil.copy(path, folder)
        if name == "uuid-rng-internal":
            # The browser RNG helper shares the same-version uuid crate's licenses.
            for license_file in ("LICENSE-APACHE", "LICENSE-MIT"):
                shutil.copy(src.with_name(f"uuid-{version}") / license_file, folder)
        if name in {"zed-xim-parser", "zed-xim-ctext"}:
            # The XIM workspace ships its shared MIT license in the root crate.
            shutil.copy(src.with_name(f"zed-xim-{version}") / "LICENSE", folder)
        if name in {"pathfinder_geometry", "pathfinder_simd"}:
            # These crates ship the notice as a source header, without a README.
            header = (src / "src/lib.rs").read_text(encoding="utf-8").split("\n\n", 1)[0]
            if "Copyright" not in header or "Apache License" not in header:
                raise RuntimeError(f"Review the license notice for {name}")
            (folder / "NOTICE.txt").write_text(header + "\n", encoding="utf-8")
        if not list(folder.iterdir()):
            shutil.copy(src / "README.md", folder)
        index.append(
            f"{name} {version} | {package['license']} | {package.get('repository') or 'https://crates.io/crates/' + name}"
        )
    (dest / "DEPENDENCIES.txt").write_text("\n".join(sorted(index)) + "\n", encoding="utf-8")
    shutil.copy("crates/notum-citations/assets/NOTICE.md", dest / "CSL.md")
    shutil.copy("crates/notum-svg/NOTICE.txt", dest / "notum-svg.txt")
    for path in Path("crates/notum-fonts/assets").iterdir():
        if path.suffix not in (".otf", ".ttf"):
            shutil.copy(path, dest)


def smoke(binary, root, portable):
    # The new process has no project, TeX cache, font overrides or Cargo environment.
    home = root / "home"
    home.mkdir()
    paper = Path(shutil.copy(binary.parent / "examples/kitchen-sync.notum", root))
    env = {"HOME": str(home), "PATH": str(home), "LANG": "C"}
    if os.name == "nt":
        # Windows needs SystemRoot to resolve system DLLs. Keep all writable
        # user directories isolated from the account running the smoke test.
        env.update(SystemRoot=os.environ["SystemRoot"], USERPROFILE=str(home),
                   TEMP=str(home), TMP=str(home))

    def run(*args):
        subprocess.run([str(binary), *args], env=env, cwd=root, check=True)

    # A CLI-only installation must not depend on an editor or nearby assets.
    executable = root / "standalone" / binary.name
    executable.parent.mkdir()
    shutil.copy(portable, executable)
    subprocess.run([executable, "check", paper.name], env=env, cwd=root, check=True)

    # A packaged CLI requires the matching resources beside the executable.
    # Missing or corrupt files must never silently change layout.
    damaged = root / "damaged" / binary.name
    damaged.parent.mkdir()
    shutil.copy(binary, damaged)
    def expect_failure(expected):
        check = subprocess.run(
            [damaged, "check", paper.name], env=env, cwd=root, capture_output=True, text=True
        )
        if check.returncode != 1 or expected not in check.stderr:
            raise RuntimeError(f"expected {expected} for damaged installation: {check.stderr}")

    expect_failure("packaged fonts directory")
    fonts = shutil.copytree(binary.parent / "fonts", damaged.parent / "fonts")
    (fonts / "NotumHan-Regular.ttf").write_bytes(b"invalid")
    expect_failure("checksum mismatch")
    run("--version")
    run("fonts")
    skill = binary.parent / "skills/notum"
    for name in SKILL_FILES:
        if checksum(skill / name) != checksum(SKILL / name):
            raise RuntimeError(f"packaged skill differs from source: {name}")
    starter = Path(shutil.copy(skill / "assets/brief.notum", root))
    run("validate", starter.name, "--lint", "--strict", "--json")
    run("build", starter.name, "--format", "pdf,html", "--out", "brief-final")
    run("preview", starter.name, "--page", "1", "--out", "brief-proof")
    handbook = binary.parent / "documentation.notum"
    if checksum(handbook) != checksum(ROOT / "docs/documentation.notum"):
        raise RuntimeError("packaged handbook differs from the source")
    run("check", handbook)
    spec = binary.parent / "language.notum"
    if checksum(spec) != checksum(ROOT / "docs/language.notum"):
        raise RuntimeError("packaged language specification differs from the source")
    run("validate", spec)
    run("build", spec, "--format", "pdf,html", "--out", "specification")
    for name in ["check", "pdf", "html", "preview", "export"]:
        run(name, paper.name)
    args = ("build", paper.name, "--format", "html,pdf,svg,png,latex-zip")
    run(*args)
    output = root / "build" / paper.stem
    first = {path.name: checksum(path) for path in output.iterdir()}
    subprocess.run([executable, *args, "--out", "portable"], env=env, cwd=root, check=True)
    if first != {path.name: checksum(path) for path in (root / "portable").iterdir()}:
        raise RuntimeError("portable and packaged output differ")
    run(*args, "--replace")
    if first != {path.name: checksum(path) for path in output.iterdir()}:
        raise RuntimeError("repeated output changed")
    for action in ("pdf", "html", "export", "preview"):
        for path in (root / "build" / action).glob("*.*"):
            if not path.name.startswith(".") and first[path.name] != checksum(path):
                raise RuntimeError(f"standalone {action} differs for {path.name}")
    subprocess.run(
        [binary, "editor", "--headless-smoke-test"],
        cwd=root, env=env, check=True, timeout=60,
    )
    return first


def web():
    target = "wasm32-unknown-unknown"
    revision = output("git", "rev-parse", "HEAD")
    subprocess.run(["./notum", "web", "--build"], check=True)
    meta = json.loads(output(
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", target
    ))
    source = ROOT / "build/web"
    pages = ROOT / "build/pages"
    pages.mkdir(exist_ok=True)
    site = pages / "notum"
    with tempfile.TemporaryDirectory(dir=pages) as tmp:
        staged = Path(tmp) / "site"
        staged.mkdir()
        stage_web(staged, source, revision, meta, target)
        if site.exists():
            site.rename(Path(tmp) / "previous")
        staged.rename(site)
    print(site)


def stage_web(site, source, revision, meta, target):
    # Only ship browser runtime files from a clean staging directory.
    assets = site / revision
    assets.mkdir()
    for name in ("notum-editor.js", "notum-editor_bg.wasm", "compiler.js", "raster.js", "tex-worker.js"):
        shutil.copy(source / name, assets)
    shutil.copytree(source / "snippets", assets / "snippets")
    licenses = assets / "notices"
    shutil.copytree("apps/cli/notices", licenses)
    notices(meta, licenses, target=target)
    shutil.copytree(source / "notices", licenses, dirs_exist_ok=True)
    # Keep JS, the worker, and the Wasm module together across cache updates.
    index = (source / "index.html").read_text()
    (site / "index.html").write_text(
        index.replace('<base href="./">', f'<base href="./{revision}/">')
    )
    subprocess.run(["python3", ROOT / "apps/editor/web/offline.py", site, assets], check=True)


def main():
    # Cargo unifies features across selected packages. Build separately so
    # the desktop image codecs stay out of the standalone CLI.
    builds = {
        binary: ["cargo", "build", "--locked", "--offline", "--release",
                 "-p", package, "--bin", binary]
        for binary, package in (("notum", "notum-cli"), ("notum-editor", "notum-editor"))
    }
    host = next(
        line.split()[1]
        for line in output("rustc", "-vV").splitlines()
        if line.startswith("host:")
    )
    suffix = ".exe" if is_windows(host) else ""
    meta = json.loads(
        output(
            "cargo",
            "metadata",
            "--offline",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            host,
        )
    )
    version = next(p["version"] for p in meta["packages"] if p["name"] == "notum-cli")
    name = f"notum-{version}-{host}"
    dist = ROOT / "build" / "dist"
    dist.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=dist.parent) as tmp:
        work = Path(tmp)
        package = work / name
        package.mkdir()
        release = Path(meta["target_directory"]) / "release"
        try:
            for executable, build in builds.items():
                if executable == "notum-editor" and host.endswith("-apple-darwin"):
                    continue  # stage_desktop uses the standalone build below.
                subprocess.run([*build, "--features", "notum-fonts/shared-fallbacks"], check=True)
                shutil.copy(release / (executable + suffix), package)
        finally:
            # Restore the regular standalone cargo outputs for source users.
            for build in builds.values():
                subprocess.run(build, check=True)
        (package / "fonts").mkdir()
        for face in ("NotumArabic-Regular.ttf", "NotumHan-Regular.ttf"):
            shutil.copy(Path("crates/notum-fonts/assets") / face, package / "fonts")
        shutil.copy("docs/language.notum", package)
        shutil.copy("docs/documentation.notum", package)
        (package / "examples").mkdir()
        shutil.copy("examples/kitchen-sync.notum", package / "examples")
        stage_skill(package)
        shutil.copytree("apps/cli/notices", package / "notices")
        notices(meta, package / "notices")
        stage_desktop(package, host, version, release)
        if host.endswith("-apple-darwin"):
            subprocess.run(
                ["codesign", "--force", "--sign", "-", "--timestamp=none", package / "Notum.app"],
                check=True,
            )
        candidate, unpacked = archive(package, host)
        if host.endswith("-apple-darwin"):
            subprocess.run(["codesign", "--verify", "--strict", unpacked / "Notum.app"], check=True)
        cli = "notum" + suffix
        hashes = smoke(unpacked / cli, work, release / cli)
        destination = dist / candidate.name
        revision = subprocess.run(
            ["git", "rev-parse", "--verify", "HEAD"],
            capture_output=True,
            text=True,
            check=False,
        )
        evidence = {
            "host": host,
            "version": version,
            "revision": revision.stdout.strip() or None,
            "dirty": bool(output("git", "status", "--porcelain"))
            if revision.returncode == 0
            else None,
            "rustc": output("rustc", "-V"),
            "checksums": {
                path.as_posix(): checksum(path)
                for path in [
                    Path("Cargo.lock"),
                    Path("docs/language.notum"),
                    Path("docs/documentation.notum"),
                    Path("examples/kitchen-sync.notum"),
                    Path("crates/notum-fonts/assets/SHA256SUMS"),
                ]
            },
            "package_sha256": save_artifact(candidate, destination),
            "outputs": hashes,
        }
        if is_windows(host):
            # Publish the CLI tested without neighbouring resources, never
            # the smaller shared-font build that needs the rest of the ZIP.
            evidence["standalone_sha256"] = save_artifact(
                work / "standalone" / cli, dist / (name + ".exe")
            )
        (dist / (name + ".evidence.json")).write_text(
            json.dumps(evidence, indent=2, sort_keys=True) + "\n"
        )
        print(destination)


if __name__ == "__main__":
    os.chdir(ROOT)
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--web", action="store_true", help="stage the static Pages site")
    mode.add_argument("--skill", action="store_true", help="package only the Notum agent skill")
    args = parser.parse_args()
    if args.skill:
        skill_archive(ROOT / "build/dist")
    elif args.web:
        web()
    else:
        main()
