"""Build the offline packages or stage the browser editor for GitHub Pages."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[3]
os.chdir(ROOT)


def output(*args):
    return subprocess.check_output(args, text=True).strip()


def checksum(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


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
            header = (src / "src/lib.rs").read_text().split("\n\n", 1)[0]
            if "Copyright" not in header or "Apache License" not in header:
                raise RuntimeError(f"Review the license notice for {name}")
            (folder / "NOTICE.txt").write_text(header + "\n")
        if not list(folder.iterdir()):
            shutil.copy(src / "README.md", folder)
        index.append(
            f"{name} {version} | {package['license']} | {package.get('repository') or 'https://crates.io/crates/' + name}"
        )
    (dest / "DEPENDENCIES.txt").write_text("\n".join(sorted(index)) + "\n")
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

    def run(*args):
        subprocess.run([str(binary), *args], env=env, cwd=root, check=True)

    # A CLI-only installation must not depend on an editor or nearby assets.
    executable = root / "standalone" / "notum"
    executable.parent.mkdir()
    shutil.copy(portable, executable)
    subprocess.run([executable, "check", paper.name], env=env, cwd=root, check=True)

    # A packaged CLI requires the matching resources beside the executable.
    # Missing or corrupt files must never silently change layout.
    damaged = root / "damaged" / "notum"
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
    spec = binary.parent / "language.notum"
    if checksum(spec) != checksum(ROOT / "docs/language.notum"):
        raise RuntimeError("packaged language specification differs from the source")
    run("validate", spec)
    run("build", spec, "--format", "pdf,html", "--out", "specification")
    for name in ["check", "pdf", "html", "preview", "export"]:
        run(name, paper.name)
    args = ("build", paper.name, "--format", "html,pdf,svg,png")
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
    for name in ("notum-editor.js", "notum-editor_bg.wasm", "compiler.js", "raster.js"):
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
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        package = work / name
        package.mkdir()
        release = Path(meta["target_directory"]) / "release"
        try:
            for executable, build in builds.items():
                subprocess.run([*build, "--features", "notum-fonts/shared-fallbacks"], check=True)
                shutil.copy(release / executable, package)
        finally:
            # Restore the regular standalone cargo outputs for source users.
            for build in builds.values():
                subprocess.run(build, check=True)
        (package / "fonts").mkdir()
        for face in ("NotumArabic-Regular.ttf", "NotumHan-Regular.ttf"):
            shutil.copy(Path("crates/notum-fonts/assets") / face, package / "fonts")
        shutil.copy("docs/language.notum", package)
        (package / "examples").mkdir()
        shutil.copy("examples/kitchen-sync.notum", package / "examples")
        shutil.copytree("apps/cli/notices", package / "notices")
        notices(meta, package / "notices")
        paths = sorted(f for f in package.rglob("*") if f.is_file())
        (package / "SHA256SUMS").write_text(
            "".join(f"{checksum(f)}  {f.relative_to(package)}\n" for f in paths)
        )
        destination = dist / (name + ".tar.gz")
        with tarfile.open(work / "candidate.tar.gz", "w:gz") as bundle:
            bundle.add(package, arcname=name)
        # Exercise the binary actually archived, in a different directory.
        with tarfile.open(work / "candidate.tar.gz") as bundle:
            extracted = work / "verify"
            bundle.extractall(extracted, filter="data")
        unpacked = extracted / name
        for row in (unpacked / "SHA256SUMS").read_text().splitlines():
            expected, path = row.split("  ", 1)
            if checksum(unpacked / path) != expected:
                raise RuntimeError(f"checksum mismatch for {path}")
        hashes = smoke(unpacked / "notum", work, release / "notum")
        subprocess.run(
            [unpacked / "notum", "editor", "--headless-smoke-test"],
            cwd=work, env={"PATH": str(work / "home"), "HOME": str(work / "home")},
            check=True, timeout=60,
        )
        shutil.copy(work / "candidate.tar.gz", destination)
        destination.with_suffix(".gz.sha256").write_text(
            f"{checksum(destination)}  {destination.name}\n"
        )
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
                str(path): checksum(path)
                for path in [
                    Path("Cargo.lock"),
                    Path("docs/language.notum"),
                    Path("examples/kitchen-sync.notum"),
                    Path("crates/notum-fonts/assets/SHA256SUMS"),
                ]
            },
            "package_sha256": checksum(destination),
            "outputs": hashes,
        }
        (dist / (name + ".evidence.json")).write_text(
            json.dumps(evidence, indent=2, sort_keys=True) + "\n"
        )
        print(destination)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--web", action="store_true", help="stage the static Pages site")
    if parser.parse_args().web:
        web()
    else:
        main()
