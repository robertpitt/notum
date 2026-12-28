"""Check approved font transfer, output replay and explicit conflict decisions."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from playwright.sync_api import sync_playwright

from check_browser import OBSERVE, ROOT, editor_url
from check_projects import button, command, download_project, import_package, read_package, repack, wait_paper

sys.path.insert(0, str(ROOT / "apps/cli/tools"))
from portable import prepare


def digest(data):
    return hashlib.sha256(data).hexdigest()


def change_versions(page, package, sources):
    local = sources.copy()
    incoming = sources.copy()
    local["observations.csv"] = sources["observations.csv"].replace(b"10,6", b"10,7")
    incoming["observations.csv"] = sources["observations.csv"].replace(b"10,6", b"10,8")
    local["method.notum"] = b"Local text.\n" + sources["method.notum"]
    incoming["method.notum"] = b"Incoming text.\n" + sources["method.notum"]
    incoming["main.notum"] = sources["main.notum"].replace(
        b"@bibliography", b"Incoming conclusion.\n\n@bibliography")
    command(page, "compare project changes")
    for caption, data in [
        ("Common base", package),
        ("Local version", repack(package, local)),
        ("Incoming version", repack(package, incoming)),
    ]:
        page.get_by_label(caption).set_input_files(
            {"name": "main.notum-project", "mimeType": "application/octet-stream", "buffer": data})
    button(page, "Compare").click()
    select = page.get_by_label("Choice for method.notum")
    select.wait_for()
    button(page, "Download merged project").click()
    assert select.is_visible() and select.evaluate("el => el.validity.valueMissing")
    select.select_option("local")
    page.get_by_label("Choice for observations.csv").select_option("incoming")
    with page.expect_download() as merged:
        button(page, "Download merged project").click()
    assert merged.value.suggested_filename == "merged.notum-project"
    data = merged.value.path().read_bytes()
    assert read_package(data) == incoming | {"method.notum": local["method.notum"]}
    assert download_project(page).read_bytes() == package
    return digest(data)


def exchange(page, url, work, cli):
    root = prepare(work / "font-project")
    for args in [("pack", root, "--out", work / "packed"),
                 ("build", root, "--project-settings", "--bundle", "--out", work / "delivery")]:
        subprocess.run([cli, *args], check=True, stdout=subprocess.DEVNULL)
    reference = (work / "packed/main.notum-project").read_bytes()
    sources = read_package(reference)
    assert "main.notum.settings.json" in sources and "fonts/project-atlas/regular.otf" in sources
    bundle = work / "delivery/main.delivery.zip"
    page.set_default_timeout(90000)
    page.add_init_script(OBSERVE)
    page.goto(url)
    page.wait_for_function("builds.length && rasters.length")
    with page.expect_file_chooser() as picker:
        command(page, "open project folder")
    picker.value.set_files(root.parent)
    button(page, "Open").click()
    wait_paper(page, 1)
    transfer = download_project(page).read_bytes()
    assert transfer == reference
    # A valid archive checksum cannot override an unapproved request.
    name = "main.notum.settings.json"
    request = json.loads(sources[name])
    request["share"] = False
    import_package(page, repack(transfer, sources | {name: json.dumps(request).encode()}))
    dialog = page.get_by_role("dialog", name="Unable to open project")
    assert "share=true" in dialog.inner_text()
    button(page, "OK").click()
    assert page.evaluate("builds.length") == 2
    import_package(page, transfer)
    wait_paper(page, 2)
    assert page.evaluate("JSON.stringify(builds[1].pages) === JSON.stringify(builds[2].pages)")
    command(page, "build from project settings")
    review = page.get_by_role("dialog", name="Build from project settings")
    assert "A clock for the sampling bench" in review.inner_text()
    button(page, "Cancel").click()
    command(page, "build from project settings")
    with page.expect_download() as delivery:
        button(page, "Build").click()
    actual = delivery.value.path()
    assert actual.read_bytes() == bundle.read_bytes()
    with ZipFile(actual) as archive:
        assert archive.testzip() is None
        files = archive.namelist()
    return {"project": digest(reference), "delivery": digest(bundle.read_bytes()), "files": files,
            "unapproved_settings_rejected": True,
            "mixed_resolution": change_versions(page, transfer, sources)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--engine", choices=["chromium", "webkit", "firefox"], default="chromium")
    args = parser.parse_args()
    with editor_url(False, True) as url, sync_playwright() as pw, TemporaryDirectory(dir=ROOT / "build") as tmp:
        browser = getattr(pw, args.engine).launch(executable_path=os.environ.get(args.engine.upper()),
            args=["--enable-unsafe-swiftshader"] if args.engine == "chromium" else [])
        try:
            page = browser.new_page(viewport={"width": 1340, "height": 860})
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            result = exchange(page, url, Path(tmp), args.cli)
            assert not errors, errors
            print(json.dumps(dict(engine=args.engine, version=browser.version, **result), indent=2))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
