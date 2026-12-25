"""Check a local Kitchen Sync HTML export in headless Chromium with Playwright."""
from pathlib import Path
import os
import sys
from playwright.sync_api import sync_playwright

with sync_playwright() as p:
    browser = p.chromium.launch(executable_path=os.environ.get("CHROMIUM"))
    page = browser.new_page()
    page.goto(Path(sys.argv[1]).resolve().as_uri())
    assert page.locator("hr.pagebreak").count() == 23
    assert page.locator("math").count() == 111
    specimens = page.locator('p.p').filter(has_text="Salt, lemon & thyme")
    assert specimens.count() == 3
    assert specimens.evaluate_all("ps => ps.every(p => p.style.fontSize === '15pt')")
    assert page.locator('p[lang="ar"]').evaluate("n => getComputedStyle(n).direction") == "rtl"
    assert "四分钟" in page.locator('p[lang="zh-Hans"]').inner_text()
    # Figure data tables are separate from the two authored tables.
    assert page.locator("table[id] tbody tr").count() == 13
    assert page.locator('table th[colspan="2"]').count() == 1
    assert page.locator('table td[rowspan]').count() == 2
    assert page.locator('table td math mover').count() == 1
    assert page.locator('article h4.subsubsection').count() == 1
    assert page.locator("img").count() == 4
    assert page.evaluate("Array.from(document.images).every(i => i.naturalWidth > 0 && i.alt)")
    for width in [320, 768, 1280]:
        page.set_viewport_size({"width": width, "height": 800})
        assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
        print(width, "px fits")
    page.keyboard.press("Tab")
    assert page.locator(":focus").inner_text() == "Skip to article"
    page.keyboard.press("Enter")
    assert page.url.endswith("#notum!main")
    # Chromium also puts horizontally scrolling equations in the tab order.
    controls = page.locator('article :is(a, summary, [tabindex="0"])')
    for index in range(controls.count()):
        page.keyboard.press("Tab")
        while page.evaluate("document.activeElement.matches('.equation')"):
            assert page.evaluate("document.activeElement.scrollWidth > document.activeElement.clientWidth")
            page.keyboard.press("Tab")
        assert controls.nth(index).evaluate("el => el === document.activeElement"), (
            index, page.evaluate("document.activeElement.outerHTML.slice(0, 120)")
        )
    page.keyboard.press("Enter")
    assert page.evaluate("document.querySelector(':target') !== null")
    print(page.locator("article a").count(), "article links keyboard reachable")
    browser.close()
