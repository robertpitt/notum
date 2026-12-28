"""Exercise the four release projects locally. Never upload or retain publisher files.

Run --help for the pinned inputs. Only --tex invokes Tectonic, always from
a fresh offline directory. Inspect human and device requirements separately.
"""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile
from xml.etree import ElementTree
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[3]
PROJECTS = ROOT / "apps/cli/tests/fixtures/roadmap"
TEMPLATES = "article report book thesis ieee acm springer elsevier lncs revtex".split()


def digest(file):
    return hashlib.sha256(file.read_bytes()).hexdigest()


def run(*args, cwd=ROOT, timeout=120):
    result = subprocess.run(args, cwd=cwd, capture_output=True, text=True,
                            errors="replace", timeout=timeout)
    if result.returncode:
        raise RuntimeError((result.stderr or result.stdout or str(args[0]))[-900:])
    return result.stdout


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def validate(validator, path, flavour):
    raw = run(validator, "--flavour", flavour, "--format", "xml", path)
    reports = ElementTree.fromstring(raw).findall(".//validationReport")
    require(len(reports) == 1, "missing or ambiguous veraPDF report")
    report = reports[0]
    require(report.get("jobEndStatus") == "normal" and report.get("isCompliant") == "true",
            f"{path.name} failed {flavour} validation")
    return report.get("profileName")


def print_check(module, proof):
    # Load a trusted, locally installed checker. No manuscript code or downloads.
    script = """
    const result = require(process.argv[1]).validatePdfX(require("fs").readFileSync(process.argv[2]))
    console.log(JSON.stringify(result))
    """
    result = json.loads(run("node", "-e", script, module, proof))
    require(result.get("valid") is True and not result.get("errors"),
            f"PDF/X-4 structural checks failed: {result.get('errors')}")
    return result


def publish(args, work, group):
    stem = "handout" if group == "teaching" else "main"
    root = PROJECTS / group / f"{stem}.notum"
    package = work / "package"
    received = work / "received"
    run(args.cli, "pack", root, "--out", package)
    archive = package / f"{stem}.notum-project"
    with archive.open("rb") as source_file:
        size = int.from_bytes(source_file.read(4), "little")
        manifest = json.loads(source_file.read(size))
    require(len(manifest["fonts"]) == 64, "missing bundled font fingerprint")
    run(args.cli, "unpack", archive, "--out", received)
    require((received / root.name).read_bytes() == root.read_bytes(), "changed root")
    results = []
    for name, source in [("original", root), ("reopened", received / root.name)]:
        out = work / name
        run(args.cli, "build", source, "--out", out,
            "--format", "pdf,html,svg,png,pdf-a2u,pdf-ua1,press-proof",
            "--pdf-title", f"Study & test <2026> / {group}",
            "--rgb-icc", args.rgb_icc, "--printer-icc", args.printer_icc,
            "--print-condition", args.condition, "--bleed-mm", str(args.bleed_mm))
        results.append({p.name: digest(p) for p in sorted(out.iterdir())
                        if not p.name.startswith(".")})
    require(results[0] == results[1], "offline rebuild changed files")
    document = out / f"{stem}.pdf"
    text = run("pdftotext", "-layout", document, "-")
    require(text.strip(), "no selectable text")
    profiles = {}
    for suffix, flavour in [("ua1", "ua1"), ("a2u", "2u")]:
        path = out / f"{stem}.{suffix}.pdf"
        profiles[suffix] = validate(args.verapdf, path, flavour)
        require(run("pdftotext", "-layout", path, "-") == text, "text changed in " + suffix)
    pages = len(list(out.glob("*.svg")))
    require(pages >= (100 if group == "book" else 1), "too few pages")
    require(len(list(out.glob("*.png"))) == pages, "missing raster pages")
    proof = out / f"{stem}.proof.pdf"
    info = run("pdfinfo", "-box", "-f", "1", "-l", str(pages), proof)
    boxes = {}
    for key in ("MediaBox", "BleedBox", "TrimBox"):
        boxes[key] = [list(map(float, row.split())) for row in
                      re.findall(key + r":\s*([^\n]+)", info)]
        require(len(boxes[key]) == pages, "missing page boxes")
    for media, bleed, trim in zip(*boxes.values(), strict=True):
        require(media == bleed and len(trim) == len(media) == 4, "incorrect bleed")
        for x, y, sign in zip(media, trim, [1, 1, -1, -1], strict=True):
            require(abs((y-x)*sign - args.bleed_mm*72/25.4) < .02, "incorrect trim")
    if group == "design":
        widths = [x2 - x1 for x1, _, x2, _ in boxes["TrimBox"]]
        require(len(widths) == 4 and all(
            abs(width - widths[0] * panels) < .03
            for width, panels in zip(widths, (1, 2, 2, 1), strict=True)),
            "TIDE foldouts must be twice the closed width after trim. Use the authored 3 mm bleed.")
    require(run("pdftotext", "-layout", proof, "-") == text, "text changed in print proof")
    if args.pdfnative:
        profiles["x4_structure"] = print_check(args.pdfnative, proof)
    return dict(pages=pages, package=digest(archive), matched_rebuild=True,
                inputs=manifest["files"], fonts=manifest["fonts"],
                machine_checks=profiles, print_boxes_checked=pages,
                files={k: v for k, v in results[0].items() if not k.endswith((".svg", ".png"))})


EDITS = [
    ("Start a timer", "Restart the timer"),
    (r"\frac{1}{t}", r"\frac{7}{t}"),
    ("1 & 60 & 30 & 20 & 15", "1 & 47 & 30 & 20 & 15"),
    ("{Smith_2020,Jones}", "{Jones,Smith_2020}"),
]


def verify_fraction(pdf, numerator):
    # Find the actual numerator over t. A page number or a table entry
    # containing the same digit must not count as an edited equation.
    root = ElementTree.fromstring(run("pdftotext", "-bbox", pdf, "-"))
    for page in root.findall(".//{*}page"):
        words = [(w.text, (float(w.get("xMin")) + float(w.get("xMax"))) / 2,
                  float(w.get("yMin"))) for w in page.iterfind(".//{*}word")]
        for value, x, y in words:
            if value == numerator and any(
                    other in ("t", "𝑡") and abs(x - tx) < 3 and 5 < ty - y < 25
                    for other, tx, ty in words):
                return
    raise ValueError(f"cannot locate the typeset fraction {numerator}/t")


def trial(args, work, template):
    out = work / "export"
    extra = []
    if template == "springer" and args.springer_assets and not args.compare_zips:
        extra = ["--template-assets", args.springer_assets]
    run(args.cli, "latex", PROJECTS / "paper/main.notum", "--template", template,
        "--zip", "--out", out, *extra)
    archive = out / "main.zip"
    # Only compile a freshly generated, known fixture. Never execute an
    # arbitrary received project, even if the caller supplied a ZIP folder.
    expected = digest(archive)
    for folder in args.compare_zips:
        received = folder / f"{template}.zip"
        require(received.stat().st_size == archive.stat().st_size
                and digest(received) == expected, f"{template}: differing receiver ZIP")
    results = {}
    for variant in ("original", "edited"):
        folder = work / variant
        folder.mkdir()
        # Only extract this run's generated, single-root fixture, never user ZIPs.
        with ZipFile(archive) as files:
            for name in files.namelist():
                require(Path(name).name == name and "\\" not in name and ":" not in name,
                        "unexpected ZIP path")
                with (folder / name).open("xb") as output:
                    output.write(files.read(name))
        if template == "springer":
            if args.compare_zips and args.springer_assets:
                for name in ("sn-jnl.cls", "sn-mathphys-num.bst"):
                    shutil.copyfile(args.springer_assets / name, folder / name)
            if args.cmr9:
                shutil.copyfile(args.cmr9, folder / "cmr9.pfb")
        source = folder / "main.tex"
        tex = source.read_text(encoding="utf-8")
        if variant == "edited":
            for before, after in EDITS:
                require(tex.count(before) == 1, f"not editable or fixture changed at {before}")
                tex = tex.replace(before, after)
            source.write_text(tex, encoding="utf-8")
        run("tectonic", "--only-cached", "--untrusted", "--keep-logs",
            "--keep-intermediates", "main.tex", cwd=folder)
        log = (folder / "main.log").read_text(errors="replace")
        errors = re.findall(r"(?im)^.*(?:Overfull \\[hv]box|Missing character:|"
                            r"undefined (?:citations|references)|"
                            r"(?:citation|reference) .+ undefined).*$", log)
        require(not errors, " / ".join(errors[:3]))
        pdf = folder / "main.pdf"
        verify_fraction(pdf, "7" if variant == "edited" else "1")
        extracted = run("pdftotext", "-layout", pdf, "-")
        text = " ".join(extracted.split())
        phrase, cell = ("Restart the timer", "47") if variant == "edited" else ("Start a timer", "60")
        # Fixed layout preserves table rows but interleaves parallel prose columns.
        prose = " ".join(run("pdftotext", pdf, "-").split())
        require(phrase in prose and re.search(r"\b1\s+" + cell + r"\s+30\s+20\s+15\b", text),
                f"{variant} prose or table did not survive")
        aux = (folder / "main.aux").read_text(errors="replace")
        keys = re.findall(r"\\citation\{([^}]+)\}", aux)
        order = ",".join(keys).replace(" ", "")
        pair = "Jones,Smith_2020" if variant == "edited" else "Smith_2020,Jones"
        require(order.endswith(pair) or pair + "," in order, "citation order changed in TeX")
        for label in ["rate", "log", "timeline", "trend"]:
            require(r"\newlabel{" + label + "}" in aux, "missing label " + label)
        bbl = (folder / "main.bbl").read_text(errors="replace")
        require(all(k in bbl for k in ("Smith_2020", "Jones")), "missing bibliography key")
        results[variant] = {"source": digest(source), "pdf": digest(pdf)}
    return {"export": expected, "matching_archives": len(args.compare_zips), "builds": results}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--verapdf", type=Path, required=True)
    parser.add_argument("--rgb-icc", type=Path, required=True)
    parser.add_argument("--printer-icc", type=Path, required=True)
    parser.add_argument("--condition", required=True)
    parser.add_argument("--bleed-mm", type=float, required=True)
    parser.add_argument("--pdfnative", type=Path, help="trusted local pdfnative module for PDF/X structural checks")
    parser.add_argument("--tex", action="store_true", help="also run offline Tectonic")
    parser.add_argument("--compare-zips", action="append", type=Path, default=[],
                        help="verify another platform's ten ZIPs against the local export, repeatable")
    parser.add_argument("--springer-assets", type=Path, help="approved local class and style")
    parser.add_argument("--cmr9", type=Path, help="optional pre-provisioned cmr9.pfb for Springer")
    args = parser.parse_args()
    if args.compare_zips and not args.tex:
        parser.error("--compare-zips requires --tex")
    for key, value in vars(args).items():
        if isinstance(value, Path):
            setattr(args, key, value.resolve(strict=True))
    record = {
        "system": platform.platform(), "cli": digest(args.cli),
        "version": run(args.cli, "--version").strip(),
        "validator": run(args.verapdf, "--version").splitlines()[0],
        "rgb": digest(args.rgb_icc), "printer": digest(args.printer_icc),
        "condition": args.condition, "bleed_mm": args.bleed_mm,
        "unverified": ["human reading", "full PDF/X-4 preflight", "other hosts"],
        "projects": {}, "templates": {}, "failures": {},
    }
    if args.pdfnative:
        module = json.loads((args.pdfnative / "package.json").read_text(encoding="utf-8"))
        require(module["name"] == "pdfnative", "expected pdfnative module directory")
        record["pdfnative"] = module["version"]
    else:
        record["unverified"].append("PDF/X-4 structural checker")
    if args.tex:
        record["engine"] = run("tectonic", "--version").strip()
        if args.springer_assets:
            record["springer_inputs"] = {name: digest(args.springer_assets / name)
                                         for name in ("sn-jnl.cls", "sn-mathphys-num.bst")}
        if args.cmr9:
            record["cmr9"] = digest(args.cmr9)
    else:
        record["unverified"].append("LaTeX recompilation")
    build = ROOT / "build"
    build.mkdir(exist_ok=True)
    for category, names, test in [
        ("projects", ["paper", "book", "teaching", "design"], publish),
        ("templates", TEMPLATES if args.tex else [], trial)
    ]:
        for name in names:
            with tempfile.TemporaryDirectory(dir=build) as tmp:
                try:
                    record[category][name] = test(args, Path(tmp), name)
                except (ValueError, RuntimeError, OSError, subprocess.TimeoutExpired,
                        ElementTree.ParseError) as error:
                    record["failures"][name] = str(error)
    print(json.dumps(record, indent=2, sort_keys=True))
    return int(bool(record["failures"]))


if __name__ == "__main__":
    raise SystemExit(main())
