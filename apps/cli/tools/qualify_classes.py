"""Offline class-specific checks of Notum's own four reference projects.

Use a pre-provisioned local installation. Never compile arbitrary received
archives. All intermediate files stay in an isolated temporary workspace.
"""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
from zipfile import ZipFile

from qualify_publications import (EDITS, PROJECTS, ROOT, TEMPLATES, digest, require,
                                  run, verify_fraction)

MARKERS = {
    "article": [r"\documentclass{article}", r"\section{Results}", r"\ref{log}"],
    "report": [r"\documentclass{report}", r"\chapter{Method}", r"\appendix", "Sampling limits"],
    "book": [r"\documentclass{book}", r"\maketitle", r"\pageref{pairs}",
             r"\input{chapters/01-", r"\input{chapters/05-"],
    "thesis": [r"\documentclass[oneside,openany]{book}", r"\frontmatter", "Declaration",
               "This work is original", "Acknowledgements", "Thanks to the lab",
               r"\tableofcontents", r"\mainmatter", r"\chapter{Method}", r"\chapter{Results}"],
    "ieee": [r"\documentclass[conference]{IEEEtran}", r"\IEEEauthorblockN{A. Example}",
             r"\IEEEauthorblockA", r"\bibliographystyle{IEEEtran}"],
    "acm": ["sigconf", "anonymous", r"\begin{abstract}", r"\Description{Six evenly",
            r"\bibliographystyle{ACM-Reference-Format}"],
    "springer": ["sn-mathphys-num", "{sn-jnl}", r"\affil[1]", r"\orgname{Example University}"],
    "elsevier": [r"\documentclass[preprint,12pt]{elsarticle}", r"\begin{frontmatter}",
                 r"\corref{cor1}", r"\cortext[cor1]", r"\bibliographystyle{elsarticle-num}"],
    "lncs": [r"\documentclass[runningheads]{llncs}", r"\titlerunning{Sampling rates}",
             r"\institute{Statistics, Example University", r"\bibliographystyle{splncs04}"],
    "revtex": [r"\documentclass[aps,prl,reprint,amsmath,amssymb]{revtex4-2}",
               r"\affiliation{Statistics, Example University", r"\begin{widetext}",
               r"\label{rate}", r"\end{widetext}", r"\begin{figure*}"],
}


def write(path, text):
    path.write_text(text, encoding="utf-8", newline="\n")


def prepare(work, template):
    source = work / "source"
    shutil.copytree(PROJECTS / ("book" if template == "book" else "paper"), source)
    root = source / "main.notum"
    flags = []
    if template == "book":
        flags = ["--split"]
    elif template == "thesis":
        flags = ["--declaration", "This work is original.", "--acknowledgements", "Thanks to the lab."]
    elif template == "acm":
        flags = ["--anonymous"]
    elif template == "report":
        method = source / "method.notum"
        heading, body = method.read_text(encoding="utf-8").split("\n", 1)
        write(method, body)
        write(root, root.read_text(encoding="utf-8")
                        .replace("@columns(", heading.replace("@section", "@chapter") + "\n@columns(")
                        .replace("@section(id: results)", "@chapter(id: results)")
                        .replace("@bibliography", "@appendix { Sampling limits }\nCheck the shortest interval.\n@bibliography"))
    elif template == "lncs":
        write(root, root.read_text(encoding="utf-8").replace("@title(", '@title(short_title: "Sampling rates", '))
    elif template == "revtex":
        method = source / "method.notum"
        write(method, method.read_text(encoding="utf-8").replace("@equation(id: rate)", "@equation(id: rate, span: all)"))
    return root, flags


def compile_local(folder, engine):
    # An offline process gets only freshly emitted files. Disable shell escape
    # and automatic package pulls for the provisioned TeX Live tools.
    if engine == "tectonic":
        run("tectonic", "--only-cached", "--untrusted", "--keep-logs",
            "--keep-intermediates", "main.tex", cwd=folder)
    else:
        env = dict(os.environ, openin_any="p", openout_any="p", shell_escape="f",
                   TEXMFOUTPUT=str(folder), MKTEXPK="0", MKTEXTFM="0")
        latex = [engine, "-no-shell-escape", "-halt-on-error", "-interaction=nonstopmode", "main.tex"]
        for command in (latex, ["bibtex", "main"], latex, latex):
            proc = subprocess.run(command, env=env, cwd=folder, capture_output=True, timeout=90)
            if proc.returncode:
                raise RuntimeError((proc.stdout+proc.stderr)[-720:].decode(errors="replace"))
    log = (folder / "main.log").read_text(encoding="utf-8", errors="replace")
    problems = re.findall(r"(?im)^.*(?:Overfull \\[hv]box|Missing character:|"
                          r"undefined (?:citations|references)|"
                          r"(?:citation|reference) .+ undefined).*$", log)
    require(not problems, " / ".join(problems[:4]))
    return [line.strip() for line in log.splitlines() if line.startswith("Document Class:")]


def trial(args, work, template):
    src, flags = prepare(work, template)
    out = work / "out"
    run(args.cli, "latex", src, "--template", template, *flags, "--zip", "--out", out)
    archive, = out.glob("*.zip")
    versions = {}
    for edited in (False, True):
        folder = work / ("edited" if edited else "original")
        folder.mkdir()
        with ZipFile(archive) as z:
            for name in z.namelist():
                require(re.fullmatch(r"[-A-Za-z0-9_.]+(?:/[-A-Za-z0-9_.]+)*", name)
                        and not any(p.startswith(".") for p in name.split("/")), "invalid generated path")
                dest = folder / name
                dest.parent.mkdir(exist_ok=True, parents=True)
                with dest.open("xb") as f:
                    f.write(z.read(name))
        if template == "springer":
            for name in ("sn-jnl.cls", "sn-mathphys-num.bst"):
                shutil.copyfile(args.springer_assets / name, folder / name)
            if args.cmr9:
                shutil.copyfile(args.cmr9, folder / "cmr9.pfb")
        main = (folder / "main.tex").read_text(encoding="utf-8")
        for marker in MARKERS[template]:
            require(marker in main, f"missing {marker}")
        if template == "thesis":
            offsets = [main.index(s) for s in MARKERS[template]]
            require(sorted(offsets) == offsets, "thesis front matter out of order")
        if template == "acm":
            require(all(s not in main for s in ["A. Example", "Example University", "example.org"]),
                    "anonymous metadata leaked")
        if template == "revtex":
            require(r"\bibliographystyle" not in main, "REVTeX should select its own style")
        path = folder / "main.tex"
        changes = EDITS
        if template == "book":
            chapters = sorted((folder / "chapters").glob("*.tex"))
            require(len(chapters) == 5, "expected four chapters and an appendix")
            require(r"\section*{Index}" in chapters[-1].read_text(encoding="utf-8"), "missing index")
            path = chapters[0]
            changes = [("Thirteen pairs", "Thirteen opposite pairs")]
        if edited:
            text = path.read_text(encoding="utf-8")
            for before, after in changes:
                require(text.count(before) == 1, f"ambiguous edit {before}")
                text = text.replace(before, after)
            path.write_text(text, encoding="utf-8", newline="\n")
        classes = compile_local(folder, args.engine)
        pdf = folder / "main.pdf"
        text = " ".join(run("pdftotext", pdf, "-").split())
        aux = (folder / "main.aux").read_text(encoding="utf-8", errors="replace")
        bib = (folder / "main.bbl").read_text(encoding="utf-8", errors="replace")
        if template == "book":
            for phrase in ["Thirteen opposite pairs" if edited else "Thirteen pairs",
                           "Measuring chords", "Composite rings", "Prime rings"]:
                require(phrase in text, f"missing {phrase}")
            require("field" in bib and r"\newlabel{pairs}" in aux, "missing book references")
        else:
            verify_fraction(pdf, "7" if edited else "1")
            require(("Restart the timer" if edited else "Start a timer") in text, "lost prose")
            rows = " ".join(run("pdftotext", "-layout", pdf, "-").split())
            cell = "47" if edited else "60"
            require(re.search(r"\b1\s+" + cell + r"\s+30\s+20\s+15\b", rows), "lost table edit")
            order = ",".join(re.findall(r"\\citation\{([^}]+)\}", aux)).replace(" ", "")
            pair = "Jones,Smith_2020" if edited else "Smith_2020,Jones"
            require(order.endswith(pair) or pair + "," in order, "lost citation edit")
            require(all(k in bib for k in ("Smith_2020", "Jones")), "missing bibliography")
            if template == "acm":
                require("Example University" not in text and "A. Example" not in text, "reviewer PDF leak")
        versions[folder.name] = dict(source=digest(path), pdf=digest(pdf), classes=classes,
                                     pages=int(re.search(r"(?m)^Pages:\s+(\d+)", run("pdfinfo", pdf))[1]))
    return dict(export=digest(archive), builds=versions)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--engine", choices=["tectonic", "pdflatex", "xelatex", "lualatex"],
                        default="tectonic")
    parser.add_argument("--cli", type=Path, default=ROOT / "target/release/notum")
    parser.add_argument("--springer-assets", type=Path, required=True)
    parser.add_argument("--cmr9", type=Path)
    args = parser.parse_args()
    args.cli = args.cli.resolve(strict=True)
    (ROOT / "build").mkdir(exist_ok=True)
    result = dict(cli=digest(args.cli), engine=run(args.engine, "--version").splitlines()[0],
                  epoch=os.getenv("SOURCE_DATE_EPOCH"), templates={}, failures={})
    for template in TEMPLATES:
        with tempfile.TemporaryDirectory(dir=ROOT / "build") as temp:
            try:
                result["templates"][template] = trial(args, Path(temp), template)
            except (ValueError, OSError, RuntimeError, subprocess.TimeoutExpired) as exc:
                result["failures"][template] = str(exc)
    print(json.dumps(result, sort_keys=True, indent=2))
    return int(bool(result["failures"]))


if __name__ == "__main__":
    raise SystemExit(main())
