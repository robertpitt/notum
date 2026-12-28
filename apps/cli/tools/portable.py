"""Create a disposable portable paper with explicitly approved local text faces.

Only use the checked-in Pagella test inputs. The transfer remains local, and
the math face comes from the fingerprinted application bundle.
"""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[3]
FIXTURE = ROOT / "apps/cli/tests/fixtures/roadmap/paper"
ASSETS = ROOT / "crates/notum-fonts/assets"


def prepare(destination):
    destination.mkdir(parents=True, exist_ok=False)
    for name in ("clock.svg", "method.notum", "observations.csv", "research.bib"):
        shutil.copyfile(FIXTURE / name, destination / name)
    source = (FIXTURE / "main.notum").read_text(encoding="utf-8")
    selection = "font: pagella, math_font: pagella"
    if source.count(selection) != 1:
        raise ValueError("Review the changed paper font selection")
    root = destination / "main.notum"
    root.write_text(source.replace(selection, "font: project-atlas, math_font: pagella"),
                    encoding="utf-8", newline="\n")
    family = destination / "fonts/project-atlas"
    family.mkdir(parents=True)
    resources = {f"{role}.otf": f"texgyrepagella-{role}.otf" for role in ("bold", "italic", "regular")}
    resources["LICENSE.txt"] = "tg-GUST-FONT-LICENSE.txt"
    pinned = {name: digest for digest, name in (line.split(maxsplit=1) for line in
              (ASSETS / "SHA256SUMS").read_text().splitlines() if line.strip())}
    pinned["tg-GUST-FONT-LICENSE.txt"] = "2bd69affc3da00715116f713f57eab9707e96daf3562ad0215987b15b9c16f73"
    hashes = {}
    for name, filename in resources.items():
        data = (ASSETS / filename).read_bytes()
        digest = sha256(data).hexdigest()
        if digest != pinned[filename]:
            raise ValueError(f"Recheck approved asset {filename}")
        hashes[name] = digest
        (family / name).write_bytes(data)
    approval = {"transfer": True, "embed": True, "sha256": hashes}
    (family / "permit.json").write_text(json.dumps(approval, sort_keys=True), encoding="utf-8")
    request = {"version": 1, "share": True, "template": "article",
               "title": "A clock for the sampling bench",
               "formats": ["pdf", "html", "pdf-ua1", "latex-zip", "svg", "png"]}
    (destination / "main.notum.settings.json").write_text(json.dumps(request, sort_keys=True),
                                                          encoding="utf-8")
    return root


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="new local test folder")
    print(prepare(parser.parse_args().destination))
