"""Optional Python 3.9+ helpers for the installed Notum skill. Only setup --install uses the network."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

SKILL = Path(__file__).resolve().parents[1]
WINDOWS = os.name == "nt"
LAUNCHER = "notum.cmd" if WINDOWS else "notum"
BINARY = "notum.exe" if WINDOWS else "notum"
THEMES = ("article", "report", "book", "letter", "slides")


def locate(override):
    if override:
        return Path(override).expanduser().absolute()
    if prefix := os.environ.get("NOTUM_PREFIX"):
        return Path(prefix).expanduser().absolute() / "bin" / LAUNCHER
    desktop = SKILL.parent.parent / BINARY
    if desktop.is_file() and (desktop.parent / "fonts").is_dir():
        return desktop
    if found := shutil.which("notum"):
        return Path(found).absolute()
    raise ValueError("No Notum CLI. Set NOTUM_CLI or run setup --install with a fresh prefix.")


def install(prefix):
    # Never trigger an update of an existing installation or change the user's PATH.
    prefix = prefix.expanduser().absolute()
    prefix.mkdir(parents=True, exist_ok=False)
    scripts = SKILL / "scripts"
    if WINDOWS:
        command = ["powershell.exe", "-NoProfile", "-NonInteractive", "-File", scripts / "install.ps1"]
    else:
        command = ["sh", scripts / "install.sh"]
    subprocess.run(
        command, env=dict(os.environ, NOTUM_PREFIX=str(prefix)), stdout=sys.stderr, check=True
    )
    return prefix / "bin" / LAUNCHER


def run(cli, *args, check=True):
    # Windows passes batch-file arguments through cmd.exe even with shell=False.
    if WINDOWS and cli.suffix.lower() in (".cmd", ".bat"):
        if any(re.search(r'[&|<>^%!()\r\n"]', str(arg)) for arg in (cli, *args)):
            raise ValueError("Use --cli with the direct notum.exe for paths with shell metacharacters.")
    result = subprocess.run([cli, *args], capture_output=True, encoding="utf-8")
    if check and result.returncode:
        raise ValueError(result.stderr.strip() or f"Notum exited with {result.returncode}")
    return result


def layout(directory, pages):
    summaries = []
    for page in range(1, pages + 1):
        root = ET.parse(directory / f"notum-{page}.svg").getroot()
        blocks = {}
        headings = []
        for node in root:
            key = node.get("data-block")
            kind = node.get("data-kind")
            if key and kind:
                blocks.setdefault((kind, key), None)
                if kind in ("title", "section", "subsection", "subsubsection", "chapter", "appendix"):
                    headings.append(node.get("aria-label", ""))
        summaries.append(
            {
                "page": page,
                "widthPt": round(float(root.attrib["width"].removesuffix("pt")), 2),
                "heightPt": round(float(root.attrib["height"].removesuffix("pt")), 2),
                "blocks": Counter(kind for kind, _ in blocks),
                "headings": headings,
            }
        )
    return summaries


def compile_document(args, cli):
    source = args.source.absolute()
    validation = run(
        cli, "validate", source, "--lint", "--json", *(["--strict"] if args.strict else []), check=False
    )
    if not validation.stdout:
        raise ValueError(validation.stderr.strip() or "No JSON from validation")
    report = json.loads(validation.stdout)
    report.update(command=args.command, outputs=[])
    if validation.returncode or not report["ok"]:
        report["ok"] = False
        return report

    def build(directory, formats):
        result = run(cli, "build", source, "--format", formats, "--out", directory)
        if result.stderr.strip():
            report.setdefault("messages", []).append(result.stderr.strip())

    if args.command == "build":
        out = args.out.absolute()
        if out.exists() or out.is_symlink():
            raise ValueError(f"Choose a new output directory. Already exists: {out}")
        build(out, args.format)
        report["outputs"] = [
            str(p) for p in sorted(out.rglob("*")) if p.is_file() and p.name != ".notum-pages"
        ]
        if not report["outputs"]:
            raise ValueError("The build produced no files.")
        if "svg" in args.format.split(","):
            report["layout"] = layout(out, report["pages"])
            return report
    with tempfile.TemporaryDirectory() as work:
        proof = Path(work) / "pages"
        build(proof, "svg")
        report["layout"] = layout(proof, report["pages"])
    return report


def main(args):
    if args.command == "init":
        if args.destination.suffix != ".notum":
            raise ValueError("Use a .notum destination")
        data = (SKILL / "assets" / f"{args.theme}.notum").read_bytes()
        with args.destination.open("xb") as output:
            output.write(data)
        return {"ok": True, "source": str(args.destination.absolute()), "theme": args.theme}

    cli = install(args.install) if args.command == "setup" and args.install else locate(args.cli)
    version = run(cli, "--version").stdout.strip()
    match = re.fullmatch(r"notum (\d+)\.(\d+)\.(\d+)", version)
    if not match or tuple(map(int, match.groups())) < (0, 1, 11):
        raise ValueError(f"{cli} reported {version!r}. The five themes need Notum 0.1.11 or newer.")
    if args.command == "setup":
        run(cli, "fonts")
        return {"ok": True, "cli": str(cli), "version": version}
    return compile_document(args, cli)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--cli", default=os.environ.get("NOTUM_CLI"), help="Trusted Notum executable path"
    )
    commands = parser.add_subparsers(dest="command", required=True)
    setup = commands.add_parser("setup", help="Locate Notum and test its fonts")
    setup.add_argument("--install", type=Path, metavar="PREFIX", help="Download into a new directory")
    init = commands.add_parser("init", help="Copy a theme example into a new file")
    init.add_argument("theme", choices=THEMES)
    init.add_argument("destination", type=Path)
    for name in ("inspect", "build"):
        command = commands.add_parser(name)
        command.add_argument("source", type=Path)
        command.add_argument("--strict", action="store_true", help="Fail validation on warnings")
        if name == "build":
            command.add_argument(
                "--format", default="pdf", help="Comma-separated pdf,html,svg,png,latex"
            )
            command.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        response = main(args)
    except (OSError, ValueError, subprocess.CalledProcessError, ET.ParseError) as error:
        response = {"ok": False, "command": args.command, "error": str(error), "outputs": []}
    print(json.dumps(response))
    sys.exit(0 if response["ok"] else 1)
