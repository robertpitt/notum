"""Compare locally built browser and CLI exports. No uploads or TeX execution.

Build both applications from the same checkout. Pass the same local test
profiles and printing conditions as apps/cli/tools/qualify_publications.py.
PDF products remain in temporary storage. Only --zips retains LaTeX files.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from playwright.sync_api import sync_playwright

from check_browser import OBSERVE, ROOT, editor_url
from check_projects import PAPER, button, command, download_project, import_package


def run(*args):
    subprocess.run(args, cwd=ROOT, check=True, timeout=120, stdout=subprocess.DEVNULL)


def compare(expected, actual):
    data = actual.read_bytes()
    if expected.read_bytes() != data:
        raise ValueError(f"Browser export differs from {expected}")
    return hashlib.sha256(data).hexdigest()


def images(page, stem, out, count, extension):
    command(page, "export all " + extension + " pages")
    with page.expect_download(timeout=240000) as download:
        button(page, "Download ZIP").click(timeout=240000)
    assert download.value.suggested_filename == f"{stem}.{extension}.zip"
    archive = download.value.path()
    names = [f"page-{n}.{extension}" for n in range(1, count + 1)]
    with ZipFile(archive) as files:
        assert files.namelist() == names
        for n, name in enumerate(names, 1):
            reference = out / (f"notum-{n}.svg" if extension == "svg" else f"{stem}-{n}.png")
            if files.read(name) != reference.read_bytes():
                raise ValueError(f"Browser image differs from {reference}")
    return hashlib.sha256(archive.read_bytes()).hexdigest()


def products(page, args, group, work):
    stem = "handout" if group == "teaching" else "main"
    source = PAPER.parent / group / f"{stem}.notum"
    title = f"Study & test <2026> / {group}"
    run(args.cli, "pack", source, "--out", work / "packed")
    package = work / "packed" / f"{stem}.notum-project"
    out = work / "published"
    run(args.cli, "build", source, "--out", out,
        "--format", "pdf,html,svg,png,pdf-a2u,pdf-ua1,press-proof", "--pdf-title", title,
        "--rgb-icc", args.rgb_icc, "--printer-icc", args.printer_icc,
        "--print-condition", args.condition, "--bleed-mm", str(args.bleed_mm))

    previous = page.evaluate("builds.length")
    import_package(page, package.read_bytes(), stem)
    page.wait_for_function("n => builds.length > n", arg=previous)
    error = page.evaluate("builds.at(-1).error")
    if error:
        raise ValueError(error)
    result = {"pages": page.evaluate("builds.at(-1).pages.length"),
              "package": compare(package, download_project(page, stem))}
    for extension in ("svg", "png"):
        result[extension + ".zip"] = images(page, stem, out, result["pages"], extension)
    for suffix in ("pdf", "html"):
        with page.expect_download() as download:
            command(page, "export " + suffix)
        result[suffix] = compare(out / f"{stem}.{suffix}", download.value.path())
    for profile in ("ua1", "a2u", "press"):
        command(page, "export pdf profile")
        page.get_by_label("PDF profile", exact=True).select_option(value=profile)
        page.get_by_label("Document title").fill(title)
        if profile != "ua1":
            page.get_by_label("RGB colour profile").set_input_files(args.rgb_icc)
        if profile == "press":
            page.get_by_label("Printer CMYK profile").set_input_files(args.printer_icc)
            page.get_by_label("Printing condition").fill(args.condition)
            page.get_by_label("Bleed in millimetres").fill(str(args.bleed_mm))
        with page.expect_download() as download:
            button(page, "Download").click()
        suffix = "proof" if profile == "press" else profile
        result[profile] = compare(out / f"{stem}.{suffix}.pdf", download.value.path())
    return result


def templates(page, args, work):
    result = {}
    for name in "article report book thesis ieee acm springer elsevier lncs revtex".split():
        out = work / name
        run(args.cli, "latex", PAPER / "main.notum", "--template", name, "--zip", "--out", out)
        command(page, "configure latex export")
        page.keyboard.insert_text("template " + name)
        page.keyboard.press("Enter")
        page.keyboard.insert_text("export now")
        with page.expect_download() as download:
            page.keyboard.press("Enter")
        result[name] = compare(out / "main.zip", download.value.path())
        if args.zips:
            download.value.save_as(args.zips / f"{name}.zip")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--rgb-icc", type=Path, required=True)
    parser.add_argument("--printer-icc", type=Path, required=True)
    parser.add_argument("--condition", required=True)
    parser.add_argument("--bleed-mm", type=float, required=True)
    parser.add_argument("--zips", type=Path, help="new output directory for browser LaTeX archives")
    args = parser.parse_args()
    for key in ("cli", "rgb_icc", "printer_icc"):
        setattr(args, key, getattr(args, key).resolve(strict=True))
    if args.zips:
        args.zips.mkdir(parents=True)
    with editor_url(False, True) as url, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"),
                                     args=["--enable-unsafe-swiftshader"])
        try:
            page = browser.new_page(viewport={"width": 1340, "height": 860})
            page.set_default_timeout(90000)
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.add_init_script(OBSERVE)
            page.goto(url)
            page.wait_for_function("builds.length && rasters.length")
            report = {"browser": browser.version, "projects": {}}
            with TemporaryDirectory(dir=ROOT / "build") as tmp:
                for group in ("paper", "teaching", "design", "book"):
                    report["projects"][group] = products(page, args, group, Path(tmp) / group)
                    if group == "paper":
                        report["templates"] = templates(page, args, Path(tmp) / "latex")
            if errors:
                raise ValueError(errors)
            print(json.dumps(report, indent=2))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
