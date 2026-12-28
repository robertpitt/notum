"""Compare the public products of two local four-project CLI runs.

Keep every raw hash. Explain only tiny differences in SVG path data across
math libraries. All other content, including inline SVG text, must match.
This does not change or approve a baseline.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import re

from qualify import geometry_digest
from qualify_publications import PROJECTS, ROOT, TEMPLATES, digest, require, run

SOURCES = ("paper", "design", "teaching", "book")
PATH = re.compile(rb'<path\b[^>]*? d="([^"]*)"')
NUMBER = re.compile(rb"[-+]?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?")


def generate(args):
    folder = args.directory
    folder.mkdir(parents=True, exist_ok=False)
    for group in SOURCES:
        src = PROJECTS / group / ("handout.notum" if group == "teaching" else "main.notum")
        run(args.cli, "pack", src, "--out", folder / f"pkg-{group}")
        run(args.cli, "build", src, "--out", folder / group,
            "--format", "pdf,html,svg,png,pdf-a2u,pdf-ua1,press-proof",
            "--pdf-title", f"Study & test <2026> / {group}",
            "--rgb-icc", args.rgb_icc, "--printer-icc", args.printer_icc,
            "--print-condition", "Generic CMYK test", "--bleed-mm", "3")
    zips = folder / "zips"
    zips.mkdir()
    for name in TEMPLATES:
        out = folder / f"export-{name}"
        run(args.cli, "latex", PROJECTS / "paper/main.notum", "--template", name,
            "--zip", "--out", out)
        (zips / f"{name}.zip").write_bytes((out / "main.zip").read_bytes())


def inventory(directory):
    names = [*SOURCES, *("pkg-" + name for name in SOURCES), "zips"]
    files = {p.relative_to(directory).as_posix(): digest(p)
             for name in names for p in sorted((directory / name).iterdir())
             if not p.name.startswith(".") and p.is_file()}
    require(len(files) == 266, "expected 266 products including single copies of ten ZIPs")
    return files


def coordinates(raw):
    numbers = []

    def store(match):
        numbers.append(float(match[0]))
        return b"#"

    def mask(match):
        return match[0][:match.start(1) - match.start()] + NUMBER.sub(store, match[1]) + b'"'

    return PATH.sub(mask, raw), numbers


def compare(base, other):
    expected, actual = inventory(base), inventory(other)
    require(expected.keys() == actual.keys(), "different file sets")
    changed = {}
    for key, value in actual.items():
        if value == expected[key]:
            continue
        require(key.endswith((".svg", ".html")), f"binary mismatch {key}")
        left, right = (p.joinpath(key).read_bytes() for p in (base, other))
        a, x = coordinates(left)
        b, y = coordinates(right)
        require(a == b and len(x) == len(y), f"change outside SVG path coordinates in {key}")
        deltas = [abs(l - r) for l, r in zip(x, y) if l != r]
        require(deltas and max(deltas) < 1e-10, f"unexpected path change in {key}")
        require(geometry_digest(left) == geometry_digest(right), f"geometry changed in {key}")
        changed[key] = dict(sha256=value, coordinates=len(deltas), max_delta=max(deltas))
    return dict(identical=len(actual)-len(changed), geometry_only=changed,
                aggregate=sha256(json.dumps(actual, sort_keys=True).encode()).hexdigest())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    build = commands.add_parser("build")
    build.add_argument("directory", type=Path)
    build.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    build.add_argument("--rgb-icc", required=True, type=Path)
    build.add_argument("--printer-icc", required=True, type=Path)
    check = commands.add_parser("check")
    check.add_argument("directory", type=Path)
    check.add_argument("others", nargs="+", type=Path)
    args = parser.parse_args()
    args.directory = args.directory.resolve()
    if args.command == "build":
        args.cli = args.cli.resolve(strict=True)
        args.rgb_icc = args.rgb_icc.resolve(strict=True)
        args.printer_icc = args.printer_icc.resolve(strict=True)
        generate(args)
        return
    require(len({p.name for p in args.others}) == len(args.others), "choose distinct host names")
    print(json.dumps(dict(reference=inventory(args.directory),
                          comparisons={p.name: compare(args.directory, p) for p in args.others}), indent=2))


if __name__ == "__main__":
    main()
