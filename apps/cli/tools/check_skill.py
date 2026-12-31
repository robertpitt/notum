"""Exercise an extracted Notum agent skill offline with the supplied compiler."""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile

from release import ROOT, SKILL, skill_archive
from skill_reference import sync


def check(work, cli):
    skill_archive(work)
    with zipfile.ZipFile(work / "notum-skill.zip") as archive:
        archive.extractall(work)
    skill = work / "notum"
    helper = skill / "scripts/notum.py"
    env = dict(os.environ, NOTUM_CLI=str(cli))
    env.pop("NOTUM_PREFIX", None)

    def invoke(*args, success=True):
        result = subprocess.run(
            [sys.executable, helper, *args], cwd=work, env=env, capture_output=True, encoding="utf-8"
        )
        if (result.returncode == 0) != success:
            raise AssertionError((args, result.returncode, result.stdout, result.stderr))
        response = json.loads(result.stdout)
        assert response["ok"] is success, response
        return response

    assert Path(invoke("setup")["cli"]).samefile(cli)
    invoke("--cli", work / "missing", "setup", success=False)
    invoke("setup", "--install", work, success=False)

    for theme, width, height, pages in (
        ("article", 210, 297, 1),
        ("report", 210, 297, 1),
        ("book", 148, 210, 1),
        ("letter", 210, 297, 1),
        ("slides", 224, 126, 2),
    ):
        source = work / f"my {theme}.notum"
        invoke("init", theme, source)
        invoke("init", "article", source, success=False)
        assert source.read_bytes() == (skill / "assets" / f"{theme}.notum").read_bytes()
        report = invoke("build", source, "--out", theme, "--strict")
        assert report["pages"] == len(report["layout"]) == pages, report
        for page in report["layout"]:
            assert abs(page["widthPt"] - width * 72 / 25.4) < 0.01, page
            assert abs(page["heightPt"] - height * 72 / 25.4) < 0.01, page
            assert page["blocks"], page
        if theme == "report":
            assert page["blocks"]["figure"] == page["blocks"]["table"] == 1
        if theme == "slides":
            assert "east window" in report["layout"][1]["headings"][0]
        (pdf,) = report["outputs"]
        assert Path(pdf).read_bytes().startswith(b"%PDF-")
        print(f"{theme} passed ({pages} pages)")

    brief = skill / "assets/brief.notum"
    report = invoke(
        "build", brief, "--format", "pdf,html,png,svg,latex", "--out", "exports", "--strict"
    )
    suffixes = {Path(name).suffix for name in report["outputs"] if Path(name).stat().st_size}
    assert suffixes == {".pdf", ".html", ".png", ".svg", ".tex"}, report
    assert "reading room" in (work / "exports/brief.html").read_text(encoding="utf-8")
    invoke("build", brief, "--out", "exports", success=False)

    snippets = 0
    for guide in sorted(skill.rglob("*.md")):
        content = guide.read_text(encoding="utf-8")
        prose = re.sub(r"(`{1,3}).*?\1", "", content, flags=re.S)
        for link in re.findall(r"\]\(([^)]+)\)", prose):
            if link.startswith(("https://", "#")):
                continue
            path = (guide.parent / link.split("#")[0]).resolve()
            assert path.is_relative_to(skill) and path.is_file(), (guide, link)
        for example in re.findall(r"^```notum\n(.*?)^```", content, re.M | re.S):
            source = work / f"example-{snippets}.notum"
            source.write_text(example, encoding="utf-8")
            invoke("inspect", source, "--strict")
            snippets += 1
    assert snippets >= 11
    print(f"{snippets} Markdown examples and all skill links passed")

    # Repair a failed revision without losing the last successful export.
    source = work / "my report.notum"
    previous = (work / "report/my report.pdf").read_bytes()
    source.write_text("@theme(unknown)\n\nTest.\n", encoding="utf-8")
    error = invoke("build", source, "--out", "fixed", success=False)
    assert error["diagnostics"][0]["primary"]["start"] == 7, error
    assert not error["outputs"] and not (work / "fixed").exists()
    source.write_text("@theme(report)\n\n# Revised counts\n\nTest.\n", encoding="utf-8")
    fixed = invoke("build", source, "--out", "fixed", "--strict")
    assert "Revised counts" in fixed["layout"][0]["headings"][0]
    assert (work / "report/my report.pdf").read_bytes() == previous
    print("Exports, diagnostics and recovery passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, required=True)
    args = parser.parse_args()
    sync(SKILL)
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=build, prefix="agent skill ") as tmp:
        check(Path(tmp), args.cli.resolve(strict=True))
