"""Run the article probes and capture a local, reproducible control record.

Usage: python3 apps/cli/tools/qualify.py [path/to/notum]
The only persistent output goes to stdout. No upload or signing step.
"""
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from xml.etree import ElementTree as ET

ROOT = Path(__file__).resolve().parents[3]
CLI = Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "target/release/notum").resolve()
FORMATS = "svg,png,html,pdf"
CONTROL = ROOT / "examples/kitchen-sync.notum"
PROBES = {
    "subsection": "@subsection { Methods }",
    "level": "@section(level: 2) { Methods }",
    "list": "@list { Apples }",
    "https": '@link("https://example.org") { DOI }',
    "code": "@code { let i = 0 }",
    "sin": r"@equation { \sin(x) }",
    "gamma": r"@equation { \gamma }",
    "text": r"@equation { \text{if} }",
    "columns": "@columns(3) { Sample. }",
    "jpeg": '@figure("sample.jpg") { Image }',
    "wide": '@columns(2) {\n@table(span: all, caption: "Test") {\nA | B\n1 | 2\n}\n}',
    "named_template": "@template(report, extends: article-v1) { margin: 18mm }\n@page(A4, template: report)\nSample.",
    "template": "@page(A4, template: report)\nSample.",
    "style": "@bibliography(style: chicago)",
    "include": '@include("chapter.notum")',
}
PARENT = {"subsection", "level"}
UNSUPPORTED = {"jpeg", "template", "style"}


def run(*args):
    return subprocess.run([CLI, *args], cwd=ROOT, capture_output=True, text=True,
                          timeout=60, env={k:v for k,v in os.environ.items() if k not in {"NOTUM_FONT_DIR", "NOTUM_FALLBACK_FONTS"}})


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def build(source, out):
    result = run("build", source, "--format", FORMATS, "--out", out, "--replace")
    if result.returncode or result.stderr:
        raise RuntimeError(f"{source.name} failed clean build: {result.stderr}")
    for suffix in FORMATS.split(","):
        if not any(p.stat().st_size for p in out.glob("*." + suffix)):
            raise RuntimeError(f"{source.name} missing {suffix}")


def audit(work):
    source = work / "probe.notum"
    (work / "chapter.notum").write_text("""@section { Methods }
@row {
@box(width: 40%) { Start }
@box(width: 60%) { Finish }
}
@panel(id: "pair", caption: "Results") {
@box(id: "first", caption: "Before") { Early }
@box(id: "last", caption: "After") { Late }
}
@table(caption: "Amounts", widths: [40%, auto], align: [left, decimal], rules: grid, stripe: on) {
Item | Price
Bolt | 0.95
Clamp | 4.5
}
See @ref("pair") and @ref("last").
""", encoding="utf-8")
    evidence = {}
    for name, body in PROBES.items():
        source.write_text(body + "\n", encoding="utf-8")
        check = run("check", source)
        if name in UNSUPPORTED | PARENT:
            if check.returncode != 1 or not check.stderr:
                raise RuntimeError(f"Expected a diagnostic for {name}, got {check}")
            evidence[name] = check.stderr.strip().replace(str(source), source.name)
            if name in UNSUPPORTED:
                continue
            source.write_text("@section { Design }\n" + body + "\n", encoding="utf-8")
            check = run("check", source)
        if check.returncode:
            raise RuntimeError(f"{name}: {check.stderr}")
        build(source, work / "probe")
        evidence[name] = {"formats": FORMATS, "standalone_error": evidence.get(name)}
    return evidence


def geometry_digest(svg):
    # Floating-point geometry varies slightly between math libraries. Keep
    # text, labels, element order and every other attribute byte-exact.
    def coordinate(match):
        value = round(float(match[0]), 5)
        return f"{value or 0:.5f}".encode()  # Treat negative zero as zero.

    def geometry(match):
        return re.sub(rb"[-+]?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?", coordinate, match[0])

    normalized = re.sub(rb' (?:d|transform|width|height)="[^"]*"', geometry, svg)
    return sha256(normalized).hexdigest()


def main():
    fonts = ROOT / "crates/notum-fonts/assets"
    for line in (fonts / "SHA256SUMS").read_text().splitlines():
        expected, name = line.split()
        if digest(fonts / name) != expected:
            raise RuntimeError("Font digest mismatch for " + name)
    with TemporaryDirectory() as tmp:
        folder = Path(tmp)
        record = dict(platform=platform.platform(), binary=digest(CLI), source=digest(CONTROL),
                      lock=digest(ROOT / "Cargo.lock"), fonts=digest(fonts / "SHA256SUMS"),
                      probes=audit(folder))
        out = folder / "control"
        build(CONTROL, out)
        sheets = sorted(out.glob("*.svg"), key=lambda path: int(path.stem.split("-")[-1]))
        roots = [ET.parse(file) for file in sheets]
        totals = dict(
            pages=len(sheets),
            links=sum(len(r.findall(".//{*}a")) for r in roots),
            math=sum(len(r.findall(".//{*}math")) for r in roots),
        )
        for name, role in (("graphs","graph"), ("drawings","draw"), ("plots","plot")):
            totals[name] = sum(len(r.findall(f'.//*[@data-role="{role}-data"]')) for r in roots)
        if totals != dict(pages=24, graphs=29, drawings=20, plots=11, links=112, math=86):
            raise RuntimeError(f"Control drift: {totals}")
        record["control"] = totals
        record["outputs"] = {p.name:digest(p) for p in sorted(out.glob("*")) if not p.name.startswith(".")}
        record["labels_sha256"] = sha256(json.dumps([
            n.get("aria-label") for r in roots for n in r.findall(".//*[@data-block]")
        ], ensure_ascii=False).encode()).hexdigest()
        bench = run("bench", CONTROL.relative_to(ROOT), "--runs", "21")
        bench.check_returncode()
        record["warm"] = json.loads(bench.stdout)
        # The exported files must match all 21 benchmark runs byte for byte.
        svg = b"".join(sheet.read_bytes() for sheet in sheets)
        if sha256(svg).hexdigest() != record["warm"]["svg_sha256"]:
            raise RuntimeError("Exported SVG differs from the benchmark")
        record["geometry_sha256"] = geometry_digest(svg)
        host = record["warm"]["platform"]
        expected = {
            "source": "d85788cd7aea6676c387894239636a38d2fee6d7b382a562f0c21c438e9b33c1",
            "labels_sha256": "2de2513e0aaf907eb2691f4c7ec7725e4345881725acad24991ffe1b8120dd7a",
            "geometry_sha256": "ed397782cd31e238aaa84bcfafd461968be6e60974c102237f858911605edbb1",
        }
        if host == "macos-aarch64":
            expected["svg_sha256"] = "dd56d3e892873075abb885396ad477f5bacc2933bc889b18e6cadbd97b2fea57"
        for field, value in expected.items():
            actual = record.get(field, record["warm"].get(field))
            if actual != value:
                raise RuntimeError(f"Kitchen Sync {field} on {host}: expected {value}, got {actual}")
        print(json.dumps(record, indent=2))


if __name__ == "__main__":
    main()
