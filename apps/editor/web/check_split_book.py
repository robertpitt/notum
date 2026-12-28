"""Prove the editable split book in an offline browser, including a failed chapter edit."""
import argparse
import json
import os
from pathlib import Path
import re
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from playwright.sync_api import sync_playwright

from check_browser import OBSERVE, ROOT, editor_url
from check_projects import PAPER, button, command, download_project, import_package
from check_tex import WATCH, digest, require, run


BOOK = PAPER.parent / "book/main.notum"
FIRST = "chapters/01-thirteen-pairs.tex"
THIRD = "chapters/03-seven-squares.tex"
BIB = "bibliography/references.bib"


def open_offline(page, package):
    page.add_init_script(OBSERVE + WATCH)
    with editor_url(False, True) as url:
        page.goto(url)
        page.wait_for_function("builds.length && rasters.length")
        import_package(page, package.read_bytes())
        page.wait_for_function("builds.at(-1)?.pages.length === 108")
        command(page, "save project offline")
        page.wait_for_function("navigator.serviceWorker.controller && document.querySelector('#storage').textContent")
    # Shut the host down too. Chromium may otherwise contact the local server
    # for background service worker updates despite page-level offline mode.
    page.context.set_offline(True)
    response = page.reload()
    require(response.from_service_worker and not page.evaluate("navigator.onLine"), "offline reload failed")
    page.wait_for_function("builds.length && rasters.length")
    command(page, "open offline project")
    button(page, "Open").click()
    page.wait_for_function("builds.at(-1)?.pages.length === 108")


def compile_book(page):
    previous = page.evaluate("buildsTex.length")
    button(page, "Compile").click()
    page.wait_for_function("n => buildsTex.length > n", arg=previous)
    return page.evaluate("buildsTex.at(-1)")


def verify(page, expected):
    with page.expect_download() as archive:
        button(page, "Download project").click()
    project = archive.value.path()
    with ZipFile(project) as actual:
        require(actual.namelist() == list(expected), "split project member list changed")
        for path, contents in expected.items():
            require(actual.read(path) == contents, "changed or missing companion " + path)

    engine = compile_book(page)
    require(not engine.get("error"), engine.get("error"))
    require(r"\bibdata{bibliography/references}" in engine["aux"] and "{field}" in engine["bbl"],
            "split bibliography was not resolved")
    log = page.locator("dialog.typeset pre").text_content()
    require(not re.search(r"(?im)^!|Overfull \\[hv]box|Missing character:|undefined (references|citations)", log),
            "check the final TeX log")
    with page.expect_download() as download:
        button(page, "Download PDF").click()
    pdf = download.value.path()
    pages = [" ".join(s.split()) for s in run("pdftotext", "-layout", pdf, "-").removesuffix("\f").split("\f")]
    text = " ".join(pages)
    require("??" not in text and "Geometry workshop" in pages[0], "front matter or cross-references missing")
    labels = {}
    for key in ("pairs", "triples", "square", "prime", "calculation", "route28-7"):
        match = re.search(r"\\newlabel\{" + key + r"\}\{\{([^}]+)\}\{(\d+)\}", engine["aux"])
        require(match, "missing label " + key)
        labels[key] = match.groups()
    contents = next((p for p in pages if "How to read a plate" in p), "")
    for key, title in zip(("pairs", "triples", "square", "prime", "calculation"),
                          ("Thirteen pairs", "Triangles in a ring", "Seven squares", "A prime ring", "Measuring chords")):
        number = labels[key][1]
        require(re.search(title + r"[ .]+" + number + r"\b", contents), "wrong contents page for " + title)
        require(title in pages[int(number) - 1], "chapter missing on page " + number)
    index = next((p for p in pages if "Chords Appendix A" in p), "")
    require("Squares Figure " + labels["route28-7"][0] in index, "index does not match the figure")
    require("Bibliography" in pages[-1], "bibliography missing")
    return {"project": digest(project), "pdf": digest(pdf), "pages": len(pages), "labels": labels}, text


def exercise(page, kit, reference):
    command(page, "configure latex export")
    for query in ("template book", "split project"):
        page.keyboard.insert_text(query)
        page.keyboard.press("Enter")
    page.keyboard.press("Escape")
    command(page, "compile latex offline")
    require(page.get_by_label("LaTeX template").input_value() == "book", "book setting lost")
    require(page.get_by_label("Split into chapter files").is_checked(), "split setting lost")
    page.get_by_label("Local TeX kit").set_input_files(kit)
    button(page, "Edit copy").click()
    selector = page.get_by_label("LaTeX file", exact=True)
    selector.wait_for(timeout=15000)

    def field(path):
        selector.select_option(value=path)
        return page.get_by_label(path, exact=True)

    with ZipFile(reference) as project:
        expected = {name: project.read(name) for name in project.namelist()}
    chapters = [path for path in expected if path.startswith("chapters/")]
    figures = [path for path in expected if path.startswith("figures/")]
    require(len(chapters) == 5 and all((r"\input{" + name + "}").encode() in expected["main.tex"]
                                       for name in chapters), "chapters were merged")
    offered = selector.locator("option").all_text_contents()
    require(set(offered) == set(chapters + ["main.tex", "preamble.tex", BIB]), f"wrong source list: {offered}")
    original, text = verify(page, expected)
    require(original["project"] == digest(reference), "original ZIP differs from the CLI")
    require("The chord atlas" in text and "Example Press" in text, "original title or citation missing")
    button(page, "Compile").click()
    require(selector.is_disabled() and not page.get_by_label("main.tex", exact=True).is_editable(), "editing enabled during compilation")
    button(page, "Cancel build").click()
    require(button(page, "Download PDF").is_disabled() and selector.is_enabled(), "cancellation left stale state")
    field(FIRST).fill(r"\undefinedNotumChapter")
    field(FIRST).evaluate("el => el.setSelectionRange(4, 10)")
    field("main.tex")
    page.once("dialog", lambda dialog: dialog.dismiss())
    button(page, "Close").click()
    chapter = field(FIRST)
    require(chapter.input_value() == r"\undefinedNotumChapter", "discard prompt lost an inactive edit")
    require(chapter.evaluate("el => [el.selectionStart, el.selectionEnd]") == [4, 10], "chapter selection lost")
    error = compile_book(page).get("error", "")
    require(FIRST + ":1" in error and button(page, "Download PDF").is_disabled(), "invalid chapter: " + error)
    for path, before, after in (
        (FIRST, "The first twelve jumps", "\\clearpage\nField notebook.\\clearpage\nThe first twelve jumps"),
        ("preamble.tex", "The chord atlas", "Edited chord atlas"),
        ("main.tex", "A field guide", "A revised guide"),
        (BIB, "Example Press", "Notum Press"),
        (THIRD, r"\label{square}", r"\label{square}\setcounter{figure}{10}"),
    ):
        require(expected[path].count(before.encode()) == 1, "changed fixture " + path)
        expected[path] = expected[path].replace(before.encode(), after.encode())
        field(path).fill(expected[path].decode())
    edited, text = verify(page, expected)
    require(all(phrase in text for phrase in ("Field notebook", "Edited chord atlas", "A revised guide", "Notum Press")),
            "one or more edits were lost")
    require(int(edited["labels"]["triples"][1]) > int(original["labels"]["triples"][1]),
            "contents did not update after chapter edit")
    require(edited["labels"]["route28-7"][0] != original["labels"]["route28-7"][0], "index did not update")
    chapter = field(FIRST)
    require(button(page, "Download PDF").is_enabled(), "switching files discarded a valid proof")
    chapter.fill("Discard this change.")
    require(button(page, "Download PDF").is_disabled(), "old proof survived an inactive chapter edit")
    page.once("dialog", lambda dialog: dialog.accept())
    button(page, "Close").click()
    return {"chapters": len(chapters), "figures": len(figures), "original": original, "edited": edited}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kit", required=True, type=Path)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    args = parser.parse_args()
    with TemporaryDirectory(dir=ROOT / "build") as tmp, sync_playwright() as pw:
        work = Path(tmp)
        run(args.cli, "pack", BOOK, "--out", work / "packed")
        run(args.cli, "latex", BOOK, "--template", "book", "--split", "--zip", "--out", work / "reference")
        package = work / "packed/main.notum-project"
        browser = pw.chromium.launch(executable_path=os.environ.get("CHROMIUM"), args=["--enable-unsafe-swiftshader"])
        try:
            page = browser.new_page(viewport={"width": 1340, "height": 900})
            page.set_default_timeout(130000)
            errors = []
            page.on("pageerror", lambda error: errors.append(str(error)))
            open_offline(page, package)
            result = exercise(page, args.kit, work / "reference/main.zip")
            require(digest(download_project(page)) == digest(package), "LaTeX edits changed the manuscript")
            require(not errors, str(errors))
            print(json.dumps({"chromium": browser.version, "kit": digest(args.kit), "cli": digest(args.cli),
                              "package": digest(package), **result}, indent=2))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
