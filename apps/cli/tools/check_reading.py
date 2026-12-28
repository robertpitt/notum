"""Inspect the offline Chromium accessibility tree of the four reference HTML editions.

Requires Playwright and a local Chromium installation. This checks structure
and interaction, leaving pronunciation and comprehension to human readers.
"""
import argparse
from collections import Counter
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import tempfile

from playwright.sync_api import sync_playwright

ROOT = Path(__file__).resolve().parents[3]
FIXTURES = ROOT / "apps/cli/tests/fixtures/roadmap"
CASES = {
    "paper": ("A clock for the sampling bench", 2, 3),
    "book": ("The chord atlas", 54, 6),
    "teaching": ("One turn of the wheel", 1, 1),
    "design": ("TIDE", 4, 0),
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def inspect(browser, group, path):
    page = browser.new_page(offline=True)
    try:
        page.goto(path.as_uri(), timeout=45000)
        page.evaluate("() => document.fonts.ready")
        title, images, maths = CASES[group]
        require(page.title() == title, f"{group} has the wrong window title")
        require(page.locator("html").get_attribute("lang") == "en", "wrong language")
        require(page.locator("h1").all_inner_texts() == [title], "wrong first heading")
        links = page.evaluate("""() => {
            const ids = Array.from(document.querySelectorAll('[id]'), node => node.id);
            const anchors = Array.from(document.links).filter(a => a.hash && a.getAttribute('href').startsWith('#'));
            return {unique: ids.length === new Set(ids).size,
                    missing: anchors.filter(a => !document.getElementById(decodeURIComponent(a.hash.slice(1)))).length,
                    count: anchors.length,
                    broken: Array.from(document.images).some(i => !i.complete || !i.naturalWidth)};
        }""")
        require(links["unique"] and not links["missing"] and not links["broken"],
                f"{group} contains unresolved targets or artwork")
        session = page.context.new_cdp_session(page)
        nodes = session.send("Accessibility.getFullAXTree")["nodes"]
        roles = Counter()
        for node in nodes:
            if node["ignored"]:
                continue
            role = node["role"]["value"]
            roles[role] += 1
            if role in ("image", "heading", "link"):
                require(node.get("name", {}).get("value", "").strip(), f"unnamed {role}")
        require(roles["article"] == 1 and roles["heading"] >= 1, "missing document structure")
        require(roles["image"] == images, "missing or duplicated graphic descriptions")
        require(roles["MathMLMath"] == maths, "wrong number of structured equations")
        if group == "paper":
            require(roles["columnheader"] == 5 and roles["doc-biblioref"] == 3,
                    "missing table headers or citations")
        if group == "book":
            require(roles["doc-footnote"] == roles["doc-noteref"] == 4,
                    "footnote count mismatch")
        if group in ("book", "paper"):
            link = page.locator("article a[href^='#']").first
            link.focus()
            link.press("Enter")
            page.wait_for_function("() => !!location.hash && !!document.querySelector(':target')")
        return {"sha256": sha256(path.read_bytes()).hexdigest(), "internal_links": links["count"],
                "headings": roles["heading"], "images": roles["image"], "math": roles["MathMLMath"]}
    finally:
        page.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--chromium", type=Path, help="path to a local Chromium executable")
    args = parser.parse_args()
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=build) as tmp, sync_playwright() as pw:
        browser = pw.chromium.launch(executable_path=args.chromium)
        try:
            results = {}
            for group in CASES:
                stem = "handout" if group == "teaching" else "main"
                src = FIXTURES / group / f"{stem}.notum"
                out = Path(tmp) / group
                subprocess.run([args.cli, "build", src, "--format", "html", "--out", out],
                               check=True, stdout=subprocess.DEVNULL, timeout=120)
                results[group] = inspect(browser, group, out / f"{stem}.html")
            print(json.dumps({"chromium": browser.version, "results": results}, indent=2))
        finally:
            browser.close()


if __name__ == "__main__":
    main()
