"""Compile original and edited paper exports in the offline browser editor.

Requires a matching local CLI, a private .notum-tex kit, Playwright and
Poppler. Print the test record to stdout. No external TeX process runs.
"""
import argparse
import json
import os
from pathlib import Path
import re
import struct
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from playwright.sync_api import sync_playwright

from check_browser import OBSERVE, ROOT, editor_url
from check_projects import PAPER, button, command, open_copy, wait_paper

sys.path.insert(0, str(ROOT / "apps/cli/tools"))
from qualify_publications import EDITS, TEMPLATES, digest, require, run, verify_fraction


# Collect only this test's auxiliary data without adding production hooks.
WATCH = """
window.buildsTex = [];
window.Worker = class extends Worker {
    constructor(...args) {
        super(...args);
        if (!new URL(args[0], document.baseURI).pathname.endsWith("/tex-worker.js")) return;
        this.addEventListener("message", ({data}) => {
            const text = new TextDecoder();
            buildsTex.push({error: data.error, aux: text.decode(data.aux), bbl: text.decode(data.bbl)});
        });
    }
};
"""


def prepare(page, url):
    page.set_default_timeout(130000)
    page.add_init_script(OBSERVE + WATCH)
    page.goto(url)
    page.wait_for_function("builds.length && rasters.length")
    with page.expect_file_chooser() as picker:
        command(page, "open project folder")
    picker.value.set_files(PAPER)
    button(page, "Open").click()
    wait_paper(page, 1)
    command(page, "save project offline")
    page.wait_for_function("navigator.serviceWorker.controller && document.querySelector('#storage').textContent")
    page.context.set_offline(True)
    response = page.reload()
    require(response.from_service_worker and not page.evaluate("navigator.onLine"), "offline reload failed")
    page.wait_for_function("builds.length && rasters.length")
    open_copy(page)


def reject_foreign_engine(page):
    # A well-formed kit directory may still contain an unapproved executable.
    kit = bytearray(b"NOTUMTX1")
    for name in (b"engine.wasm", b"bibtex.wasm", b"latex.fmt"):
        kit.extend(struct.pack("<II", len(name), 1) + name + b"x")
    command(page, "compile latex offline")
    page.get_by_label("Local TeX kit").set_input_files(
        {"name": "rejected.notum-tex", "mimeType": "application/octet-stream", "buffer": bytes(kit)})
    button(page, "Edit copy").click()
    button(page, "Compile").click()
    page.get_by_text("The engine does not match this editor", exact=False).wait_for()
    require(button(page, "Download PDF").is_disabled(), "untrusted engine offered a PDF")
    button(page, "Close").click()


def verify(pdf, log, engine, edited):
    issues = re.findall(r"(?im)^.*(?:^!|Overfull \\[hv]box|Missing character:|undefined (?:citations|references)|"
                        r"(?:citation|reference) .+ undefined).*$", log)
    require(not issues, " / ".join(issues[:3]))
    verify_fraction(pdf, "7" if edited else "1")
    text = " ".join(run("pdftotext", "-layout", pdf, "-").split())
    prose = " ".join(run("pdftotext", pdf, "-").split())
    phrase, cell = ("Restart the timer", "47") if edited else ("Start a timer", "60")
    require(phrase in prose and re.search(r"\b1\s+" + cell + r"\s+30\s+20\s+15\b", text),
            "prose or table missing")
    for label in ("rate", "log", "timeline", "trend"):
        require(r"\newlabel{" + label + "}" in engine["aux"], "missing label " + label)
    require(all(key in engine["bbl"] for key in ("Smith_2020", "Jones")), "missing bibliography key")
    order = "Jones,Smith_2020" if edited else "Smith_2020,Jones"
    # Some classes break grouped citations into individual auxiliary commands.
    if r"\citation{" + order + "}" not in engine["aux"]:
        citations = re.findall(r"\\citation\{([^}]+)\}", engine["aux"])
        require(order in ",".join(citations), "citation order lost")
    return sorted(set(re.findall(r"(?im)^.*(?:Warning:|Underfull \\[hv]box).*$", log)))


def check(page, name, kit, work, first, cli):
    command(page, "compile latex offline")
    page.get_by_label("LaTeX template").select_option(value=name)
    if first:
        page.get_by_label("Local TeX kit").set_input_files(kit)
    button(page, "Edit copy").click()
    field = page.get_by_label("main.tex", exact=True)
    tex = field.input_value()
    run(cli, "latex", PAPER / "main.notum",
        "--template", name, "--zip", "--out", work / "reference")
    expected = work / "reference/main.zip"
    result = {}
    try:
        for variant in ("original", "edited"):
            edited = variant == "edited"
            if edited:
                for before, after in EDITS:
                    require(tex.count(before) == 1, f"fixture changed at {before}")
                    tex = tex.replace(before, after)
                field.fill(tex)
                require(button(page, "Download PDF").is_disabled(), "stale PDF available")
            with page.expect_download() as archive:
                button(page, "Download project").click()
            project = archive.value.path()
            with ZipFile(project) as actual, ZipFile(expected) as reference:
                require(actual.read("main.tex").decode() == tex, "source edit lost")
                require(actual.namelist() == reference.namelist(), "project file list changed")
                for path in actual.namelist():
                    if path != "main.tex" or not edited:
                        require(actual.read(path) == reference.read(path), "different file " + path)
            previous = page.evaluate("buildsTex.length")
            button(page, "Compile").click()
            page.wait_for_function("n => buildsTex.length > n", arg=previous)
            engine = page.evaluate("buildsTex.at(-1)")
            require(not engine.get("error"), engine.get("error"))
            with page.expect_download() as download:
                button(page, "Download PDF").click()
            pdf = download.value.path()
            warnings = verify(pdf, page.locator("dialog.typeset pre").text_content(), engine, edited)
            result[variant] = {"project": digest(project), "pdf": digest(pdf), "warnings": warnings}
            print(name, variant, "passed", file=sys.stderr, flush=True)
            if first and not edited:
                # Start from a completed PDF. Neither cancellation nor an
                # invalid revision may leave that PDF available for saving.
                button(page, "Compile").click()
                button(page, "Cancel build").click()
                require(button(page, "Download PDF").is_disabled(), "cancel left a stale proof")
                field.fill(r"\undefinedNotumCommand" + "\n" + tex)
                previous = page.evaluate("buildsTex.length")
                button(page, "Compile").click()
                page.wait_for_function("n => buildsTex.length > n", arg=previous)
                require(page.evaluate("!!buildsTex.at(-1).error"), "invalid TeX accepted")
                require(button(page, "Download PDF").is_disabled(), "failure left a stale proof")
                require(field.is_editable(), "failed proof locked the editor")
    finally:
        button(page, "Close").click()
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--engine", default="chromium", choices=("chromium", "firefox", "webkit"))
    parser.add_argument("--template", action="append", choices=TEMPLATES)
    args = parser.parse_args()
    kit = args.kit.resolve(strict=True)
    with editor_url(False, True) as url, sync_playwright() as pw:
        binary = os.environ.get("CHROMIUM" if args.engine == "chromium" else args.engine.upper())
        browser = getattr(pw, args.engine).launch(executable_path=binary,
            args=["--enable-unsafe-swiftshader"] if args.engine == "chromium" else [])
        try:
            page = browser.new_page(viewport={"width": 1340, "height": 900})
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            page.on("dialog", lambda dialog: dialog.accept())
            prepare(page, url)
            reject_foreign_engine(page)
            record = {"browser": args.engine, "version": browser.version, "kit": digest(kit),
                      "offline": True, "foreign_engine_rejected": True, "templates": {}, "failures": {}}
            with TemporaryDirectory(dir=ROOT / "build") as tmp:
                for i, name in enumerate(args.template or TEMPLATES):
                    try:
                        record["templates"][name] = check(page, name, kit, Path(tmp) / name, i == 0, args.cli)
                        if i == 0:
                            record["cancel_and_invalid_edit_rejected"] = True
                    except ValueError as error:
                        record["failures"][name] = str(error)
                        print(name, "failed", error, file=sys.stderr, flush=True)
            print(json.dumps(record, indent=2))
            require(not record["failures"] and not errors, str(errors or record["failures"]))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
