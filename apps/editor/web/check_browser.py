"""Exercise the local GPUI editor after starting ./notum web. Requires Playwright."""
import argparse
import os
import threading
from contextlib import contextmanager
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from zipfile import ZipFile

from playwright.sync_api import sync_playwright

from check_projects import check_projects
from check_pwa import check_pwa


ROOT = Path(__file__).resolve().parents[3]


@contextmanager
def editor_url(pages, local):
    if not (pages or local):
        yield "http://127.0.0.1:" + os.environ.get("PORT", "8080") + "/"
        return
    site = ROOT / ("build/pages" if pages else os.environ.get("NOTUM_WEB_SITE", "build/web"))
    handler = partial(SimpleHTTPRequestHandler, directory=site)
    with ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            path = "notum/" if pages else ""
            yield f"http://127.0.0.1:{server.server_port}/{path}"
        finally:
            server.shutdown()
            thread.join()


# Observe the workers without adding test APIs or retaining raster buffers.
OBSERVE = """
window.builds = [];
window.rasters = [];
window.Worker = class extends Worker {
    constructor(...args) {
        super(...args);
        if (new URL(args[0], document.baseURI).pathname.endsWith("/tex-worker.js")) return;
        if (new URL(args[0], document.baseURI).pathname.endsWith("/raster.js")) {
            this.addEventListener("message", ({data}) => {
                if (data.error) throw Error(data.error);
                if (data.archive) return;
                rasters.push(data.pixels[0]);
            });
            return;
        }
        let pages = [];
        this.addEventListener("message", ({data}) => {
            if (data.error) {
                builds.push({error: data.error});
                return;
            }
            const [doc, delta] = JSON.parse(data.output);
            pages = delta.map((svg, i) => svg ?? pages[i]);
            builds.push({pages, changed: delta.filter(Boolean).length, rows: doc.rows});
        });
    }
};
"""


def check_pinch(page):
    # Trackpads send Ctrl+wheel. Spreading two fingers must also request a
    # sharper page, without scaling the browser or rebuilding the manuscript.
    builds = page.evaluate("builds.length")
    page.evaluate("rasters.length = 0")
    page.mouse.move(1030, 260)
    page.keyboard.down("Control")
    page.mouse.wheel(0, -25)
    page.keyboard.up("Control")
    page.wait_for_function("rasters.includes(2048)")

    session = page.context.new_cdp_session(page)
    try:
        for kind, radius in [("touchStart", 80), ("touchMove", 120), ("touchEnd", 0)]:
            points = [{"x": 1030 + i * radius, "y": 260, "id": i + 2} for i in (-1, 1)]
            session.send("Input.dispatchTouchEvent", {
                "type": kind, "touchPoints": points if radius else [],
            })
        page.wait_for_function("rasters.some(width => width > 2560)")
        assert page.evaluate("visualViewport.scale") == 1
        assert page.evaluate("builds.length") == builds
    finally:
        session.detach()


def check(page, url, revision=None):
    errors = []
    requests = []
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.on("request", lambda request: requests.append(request.url))
    page.add_init_script(OBSERVE)
    page.goto(url)
    page.wait_for_function("builds.length > 0")
    if revision:
        assert page.evaluate("document.baseURI") == f"{url}{revision}/"
    assert page.evaluate("builds[0].changed") == 63
    assert page.evaluate("builds[0].rows.length > 0")
    # Prefetch starts only once all visible pages have finished rasterising.
    page.wait_for_function("rasters.includes(1536) && rasters.includes(512)")
    page.wait_for_timeout(250)
    title = dict(x=740, y=90, width=440, height=32)
    original = page.screenshot(clip=title)
    # Scroll to another page and wait for sharp pixels. Returning to the
    # title must reuse the correct revision.
    page.mouse.move(1030, 438)
    page.evaluate("rasters.length = 0")
    page.mouse.wheel(0, 2200)
    page.wait_for_function("rasters.includes(1536)")
    page.wait_for_timeout(250)
    assert page.screenshot(clip=title) != original
    page.mouse.wheel(0, -2200)
    page.wait_for_timeout(400)
    assert page.screenshot(clip=title) == original
    assert page.evaluate("builds.length") == 1
    page.mouse.click(765, 105)
    page.wait_for_timeout(300)
    # Click-to-source puts the caret at the start of @title { Notum Documentation }.
    for _ in "@title { ":
        page.keyboard.press("ArrowRight")
    page.keyboard.insert_text("Fresh ")
    page.wait_for_function("builds.length > 1 && builds.at(-1).changed === 1")
    page.wait_for_timeout(550)
    assert page.screenshot(clip=title) != original
    with page.expect_download() as pending:
        page.mouse.click(1285, 22)
    source = (ROOT / "docs/documentation.notum").read_bytes()
    assert pending.value.path().read_bytes() == source.replace(
        b"@title { Notum Documentation }", b"@title { Fresh Notum Documentation }", 1
    )
    edited = page.screenshot(clip=title)
    # A malformed revision must leave the previous pages in place.
    page.keyboard.press("Home")
    page.keyboard.insert_text("Invalid ")
    page.wait_for_function("!!builds.at(-1).error")
    page.wait_for_timeout(350)
    assert page.screenshot(clip=title) == edited
    undo = "Meta+z" if page.evaluate("navigator.platform.startsWith('Mac')") else "Control+z"
    page.keyboard.press(undo)
    page.wait_for_function("!!builds.at(-1).pages")
    page.wait_for_timeout(350)
    assert page.screenshot(clip=title) == edited
    page.keyboard.press(undo)
    page.wait_for_function("""builds.at(-1).pages?.every((p,i) => p === builds[0].pages[i])
        && JSON.stringify(builds.at(-1).rows) === JSON.stringify(builds[0].rows)""")
    page.wait_for_timeout(450)
    assert page.screenshot(clip=title) == original
    # The document-first toolbar keeps Open in the Actions menu.
    page.mouse.click(1314, 22)
    page.wait_for_timeout(300)
    with page.expect_file_chooser() as picker:
        page.mouse.click(450, 151)  # Open…, the second action
    picker.value.set_files(ROOT / "examples/waves.notum")
    page.wait_for_function("builds.at(-1).pages?.length === 1")
    page.wait_for_timeout(350)
    modifier = "Meta" if page.evaluate("navigator.platform.startsWith('Mac')") else "Control"
    for profile, document_class in [("ieee", b"[conference]{IEEEtran}"), ("acm", b"[sigconf]{acmart}")]:
        page.keyboard.press(modifier + "+k")
        page.keyboard.insert_text(">export " + profile)
        with page.expect_download() as pending:
            page.keyboard.press("Enter")
        assert pending.value.suggested_filename == f"waves.{profile}.zip"
        with ZipFile(pending.value.path()) as project:
            assert project.testzip() is None
            assert project.read("main.tex").startswith(b"\\documentclass" + document_class)
            assert any(name.endswith(".pdf") for name in project.namelist())
    page.keyboard.press(modifier + "+k")
    for query in (">configure latex export", "template thesis", "split project", "anonymous"):
        page.keyboard.insert_text(query)
        page.keyboard.press("Enter")
    page.keyboard.insert_text("export now")
    with page.expect_download() as pending:
        page.keyboard.press("Enter")
    assert pending.value.suggested_filename == "submission.zip"
    with ZipFile(pending.value.path()) as project:
        assert project.testzip() is None
        main = project.read("main.tex")
        assert main.splitlines()[0].endswith(b"{book}")
        assert b"\\input{preamble.tex}" in main
        assert b"Anonymous review" in project.read("preamble.tex")
        chapters = [p for p in project.namelist() if p.startswith("chapters/") and p.endswith(".tex")]
        figures = [p for p in project.namelist() if p.startswith("figures/") and p.endswith(".pdf")]
        assert chapters and all(p.encode() in main for p in chapters)
        body = b"".join(project.read(p) for p in chapters)
        assert figures and all(p.encode() in body for p in figures)
    # Help reselects the original tab, including repeated requests from that tab.
    for _ in range(2):
        page.mouse.click(1127, 22)
        page.wait_for_function("document.title === 'documentation.notum'")
        page.wait_for_timeout(200)
    with page.expect_download() as handbook:
        page.mouse.click(1250, 22)
    assert handbook.value.suggested_filename == "documentation.notum"
    assert handbook.value.path().read_bytes() == source
    check_pinch(page)
    assert all(request.startswith(url) for request in requests), requests
    assert len([url for url in requests if url.endswith(".wasm")]) == 1
    assert not errors, errors
    print("Documentation rendered, edited and recovered. Waves exported to IEEE, ACM and an anonymous split thesis.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--local", action="store_true", help="serve and check build/web")
    mode.add_argument("--pages", action="store_true", help="serve and check the staged Pages site")
    args = parser.parse_args()
    with editor_url(args.pages, args.local) as url, sync_playwright() as playwright:
        browser = playwright.chromium.launch(
            executable_path=os.environ.get("CHROMIUM"),
            args=["--enable-unsafe-swiftshader"],
        )
        try:
            revision = os.environ.get("GITHUB_SHA") if args.pages else None
            viewport = {"width": 1340, "height": 860}
            page = browser.new_page(viewport=viewport)
            check(page, url, revision)
            page.close()
            check_pwa(browser.new_page(viewport=viewport), url, OBSERVE)
            check_projects(browser.new_page(viewport=viewport), url, OBSERVE)
        finally:
            browser.close()
